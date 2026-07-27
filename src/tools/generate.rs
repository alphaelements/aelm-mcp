//! Scaffold generation: build a valid `.aelm` skeleton from a part list.
//!
//! This is a pure template engine (no CLI) followed by a `validate` pass so the
//! returned skeleton is guaranteed to parse. Placement follows the Aelm
//! convention: the first instance is anchored at an absolute `place: (0, 0)` and
//! the rest are laid out on a row relative to it.

use std::fmt::Write as _;

use rmcp::model::{CallToolResult, Content};
use serde_json::json;

use crate::cli_runner::AelmCli;

use super::error_result;

/// One instance request for the scaffold.
#[derive(Debug, Clone)]
pub struct ScaffoldPart {
    pub name: String,
    pub type_name: String,
}

/// Supply-net kind recognised by the scaffold generator (t52.9). Mirrors the
/// subset of `aelm_ir::ElectricalType` that participates in implicit-supply
/// auto-bind (`net_tap_synth::electrical_types_compatible`): `Power` and
/// `Ground` pins get a `bind` net tap; every other electrical type is left
/// for the author to wire explicitly.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SupplyKind {
    Power,
    Ground,
}

impl SupplyKind {
    /// Parse the `electrical_type` string reported by `aelm parts info --json`
    /// (`"Power"` / `"Ground"`, PascalCase). Returns `None` for every other
    /// electrical type — those pins are not supply pins and get no tap.
    #[must_use]
    pub fn from_json_label(label: &str) -> Option<Self> {
        match label {
            "Power" => Some(Self::Power),
            "Ground" => Some(Self::Ground),
            _ => None,
        }
    }

    /// Lowercase DSL keyword used in `nets { NAME: <keyword> }`.
    #[must_use]
    pub fn dsl_keyword(self) -> &'static str {
        match self {
            Self::Power => "power",
            Self::Ground => "ground",
        }
    }

    /// Conventional net name for this supply kind (`VCC` / `GND`).
    #[must_use]
    pub fn net_name(self) -> &'static str {
        match self {
            Self::Power => "VCC",
            Self::Ground => "GND",
        }
    }

    /// Net-tap symbol template matching the fixture convention
    /// (`power_flag` / `gnd_flag`).
    #[must_use]
    pub fn symbol_template(self) -> &'static str {
        match self {
            Self::Power => "power_flag",
            Self::Ground => "gnd_flag",
        }
    }
}

/// A supply pin discovered on a scaffolded instance, driving one `bind` net
/// tap in the generated skeleton.
#[derive(Debug, Clone)]
pub struct SupplyPin {
    pub instance: String,
    pub pin: String,
    pub kind: SupplyKind,
}

/// Build the `.aelm` skeleton text (no validation).
///
/// `use_paths` lists `stdlib/...` library paths (e.g.
/// `stdlib/parts/passive.alib`) to import via `use "<path>"` before the
/// module. Without these, `aelm check`/`render` cannot resolve a stdlib
/// part's symbol template or pin set — DRC silently skips instances of
/// unknown parts (`resolve_part` returns `None` → the checker `continue`s),
/// so a scaffold that referenced `Resistor` without importing
/// `stdlib/parts/passive.alib` looked DRC-clean while every pin on it was
/// invisible to DRC. Emitting the import here is what makes the generated
/// skeleton *actually* validated, not just silently unchecked.
///
/// `supply_pins` lists every `power` / `ground` pin found on the scaffolded
/// instances (see [`SupplyPin`]). For each one a `nets {}` entry and a
/// `net <NAME> bind` tap instance are emitted next to the owning pin, so the
/// skeleton is DRC-clean out of the box instead of leaving every supply pin
/// dangling for the caller to wire by hand.
pub fn build_skeleton(
    module: &str,
    parts: &[ScaffoldPart],
    supply_pins: &[SupplyPin],
    use_paths: &[String],
) -> String {
    let mut out = String::new();
    out.push_str("# aelm-version: 0.6.0\n");
    for path in use_paths {
        let _ = writeln!(out, "use \"{path}\"");
    }
    if !use_paths.is_empty() {
        out.push('\n');
    }
    let _ = writeln!(out, "module {module} {{");

    if !supply_pins.is_empty() {
        out.push_str("    nets {\n");
        let mut seen_kinds = Vec::new();
        for sp in supply_pins {
            if !seen_kinds.contains(&sp.kind) {
                seen_kinds.push(sp.kind);
                let _ = writeln!(
                    out,
                    "        {}: {} {{ symbol: {} }}",
                    sp.kind.net_name(),
                    sp.kind.dsl_keyword(),
                    sp.kind.symbol_template()
                );
            }
        }
        out.push_str("    }\n");
    }

    out.push_str("    instances {\n");
    for (i, p) in parts.iter().enumerate() {
        if i == 0 {
            let _ = writeln!(out, "        {}: {} place: (0, 0)", p.name, p.type_name);
        } else {
            // Lay out subsequent parts in a row, relative to the first.
            let dx = i as i32 * 4;
            let _ = writeln!(
                out,
                "        {}: {} place: {}({dx}, 0)",
                p.name, p.type_name, parts[0].name
            );
        }
    }
    for (i, sp) in supply_pins.iter().enumerate() {
        // Offset each tap from its owning pin so co-located supply pins
        // (e.g. two grounds on the same instance) don't collide on the grid.
        let dx = 2 + i as i32;
        let _ = writeln!(
            out,
            "        {}_TAP{i}: net {} bind           place: {}.{}({dx}, 0)",
            sp.kind.net_name(),
            sp.kind.net_name(),
            sp.instance,
            sp.pin
        );
    }
    out.push_str("    }\n");
    out.push_str("}\n");
    out
}

/// `stdlib/...` library path for a part, derived from `parts info`'s
/// absolute `source_file` (e.g. `/…/stdlib/parts/passive.alib`). Returns
/// `None` for non-stdlib parts (`source != "stdlib"`, or a path that for
/// some reason doesn't contain a `stdlib/` segment) — the scaffold leaves
/// those to the caller, unchanged from pre-t52.9 behaviour.
fn stdlib_use_path(info_data: &serde_json::Value) -> Option<String> {
    if info_data.get("source")?.as_str()? != "stdlib" {
        return None;
    }
    let source_file = info_data.get("source_file")?.as_str()?;
    // `rfind`, not `find`: the embedded-stdlib extraction directory itself
    // is conventionally named `.../aelm-embedded-stdlib/stdlib/...`, so a
    // `find` would match the `stdlib` suffix of the outer directory name
    // instead of the real `stdlib/` library-path segment, producing a
    // `use` path with a duplicated `stdlib/stdlib/...` prefix.
    let idx = source_file.rfind("stdlib/")?;
    Some(source_file[idx..].to_string())
}

/// Per-part-type data needed to scaffold a DRC-checkable skeleton: the
/// power/ground pins that need a `bind` tap, and the `stdlib/...` import
/// path (if the part comes from the standard library).
struct PartScaffoldInfo {
    supply_pins: Vec<(String, SupplyKind)>,
    use_path: Option<String>,
}

/// Look up every distinct part type used by `parts` via
/// `aelm parts info <type> --json`, once per distinct `type_name` (a
/// skeleton with several instances of the same part reuses the lookup).
///
/// Drives two scaffold features: `bind` net taps for `power`/`ground` pins
/// (t52.9), and `use "stdlib/…"` imports so the generated skeleton actually
/// resolves those parts instead of being silently skipped by DRC.
async fn collect_part_scaffold_info(
    cli: &AelmCli,
    parts: &[ScaffoldPart],
) -> Result<std::collections::HashMap<String, PartScaffoldInfo>, crate::error::CliError> {
    let mut by_type = std::collections::HashMap::new();

    let distinct_types: std::collections::HashSet<&String> =
        parts.iter().map(|p| &p.type_name).collect();
    for type_name in distinct_types {
        let info = cli
            .run_json(&["parts", "info", type_name, "--json"], None)
            .await?;
        // `run_json` already surfaced any CLI-level failure via `?` above
        // (empty stdout on error never reaches this point, see
        // `AelmCli::run_json`); a missing `data` key here means the
        // envelope shape itself is unexpected, not that the part lookup
        // failed. Fall back to the raw envelope (not `Value::Null`) so a
        // missing `pins` array below still means "no supply pins found",
        // not "silently pretend the part has no pins".
        let data = info.get("data").cloned().unwrap_or(info);
        let pins = data
            .get("pins")
            .and_then(|p| p.as_array())
            .cloned()
            .unwrap_or_default();
        let supply_pins: Vec<(String, SupplyKind)> = pins
            .iter()
            .filter_map(|pin| {
                let name = pin.get("name")?.as_str()?.to_string();
                let kind = pin.get("electrical_type")?.as_str()?;
                SupplyKind::from_json_label(kind).map(|k| (name, k))
            })
            .collect();
        let use_path = stdlib_use_path(&data);
        by_type.insert(
            type_name.clone(),
            PartScaffoldInfo {
                supply_pins,
                use_path,
            },
        );
    }
    Ok(by_type)
}

/// `scaffold_circuit` — generate a skeleton and validate it.
///
/// Returns the generated source plus the validation envelope so the model can
/// see immediately whether the skeleton is DRC-clean and what to wire next.
/// Every `power` / `ground` pin on a scaffolded part gets a `net <NAME> bind`
/// tap (t52.9) so the skeleton doesn't need a manual supply-wiring pass
/// before it validates clean.
pub async fn scaffold_circuit(
    cli: &AelmCli,
    module: &str,
    parts: &[ScaffoldPart],
) -> CallToolResult {
    if parts.is_empty() {
        return CallToolResult::error(vec![Content::text(
            "scaffold_circuit requires at least one part".to_string(),
        )]);
    }
    let by_type = match collect_part_scaffold_info(cli, parts).await {
        Ok(info) => info,
        Err(e) => return error_result(&e),
    };

    let mut supply_pins = Vec::new();
    let mut use_paths: Vec<String> = Vec::new();
    for p in parts {
        let Some(info) = by_type.get(&p.type_name) else {
            continue;
        };
        for (pin_name, kind) in &info.supply_pins {
            supply_pins.push(SupplyPin {
                instance: p.name.clone(),
                pin: pin_name.clone(),
                kind: *kind,
            });
        }
        if let Some(path) = &info.use_path {
            if !use_paths.contains(path) {
                use_paths.push(path.clone());
            }
        }
    }

    let source = build_skeleton(module, parts, &supply_pins, &use_paths);

    match cli
        .run_json(&["check", "--stdin", "--json"], Some(&source))
        .await
    {
        Ok(validation) => {
            let payload = json!({
                "source": source,
                "validation": validation,
            });
            let text = serde_json::to_string_pretty(&payload).unwrap_or_else(|_| source.clone());
            CallToolResult::success(vec![Content::text(text)])
        }
        Err(e) => error_result(&e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts() -> Vec<ScaffoldPart> {
        vec![
            ScaffoldPart {
                name: "R1".to_string(),
                type_name: "Resistor".to_string(),
            },
            ScaffoldPart {
                name: "C1".to_string(),
                type_name: "Capacitor".to_string(),
            },
        ]
    }

    #[test]
    fn test_skeleton_has_version_header() {
        let s = build_skeleton("M", &parts(), &[], &[]);
        assert!(s.starts_with("# aelm-version:"));
    }

    #[test]
    fn test_skeleton_first_part_absolute_placement() {
        let s = build_skeleton("M", &parts(), &[], &[]);
        assert!(s.contains("R1: Resistor place: (0, 0)"));
    }

    #[test]
    fn test_skeleton_subsequent_part_relative_placement() {
        let s = build_skeleton("M", &parts(), &[], &[]);
        assert!(s.contains("C1: Capacitor place: R1(4, 0)"));
    }

    #[test]
    fn test_skeleton_wraps_in_module() {
        let s = build_skeleton("MyModule", &parts(), &[], &[]);
        assert!(s.contains("module MyModule {"));
        assert!(s.contains("instances {"));
    }

    #[test]
    fn test_skeleton_single_part() {
        let single = vec![ScaffoldPart {
            name: "U1".to_string(),
            type_name: "OpAmp".to_string(),
        }];
        let s = build_skeleton("Amp", &single, &[], &[]);
        assert!(s.contains("U1: OpAmp place: (0, 0)"));
        assert!(!s.contains("place: U1"));
    }

    #[test]
    fn test_skeleton_empty_parts_produces_empty_instances() {
        let s = build_skeleton("Empty", &[], &[], &[]);
        assert!(s.contains("module Empty {"));
        assert!(s.contains("instances {"));
        let instances_block = s.split("instances {").nth(1).unwrap();
        assert!(
            !instances_block.contains("place:"),
            "no instances should be generated"
        );
    }

    #[test]
    fn test_skeleton_no_supply_pins_omits_nets_block() {
        let s = build_skeleton("M", &parts(), &[], &[]);
        assert!(!s.contains("nets {"));
    }

    #[test]
    fn test_skeleton_ground_pin_emits_bind_tap() {
        let supply = vec![SupplyPin {
            instance: "U1".to_string(),
            pin: "gnd".to_string(),
            kind: SupplyKind::Ground,
        }];
        let s = build_skeleton("M", &parts(), &supply, &[]);
        assert!(
            s.contains("net GND bind"),
            "expected a `net GND bind` tap, got:\n{s}"
        );
        assert!(
            s.contains("place: U1.gnd("),
            "tap should be placed relative to the owning pin, got:\n{s}"
        );
    }

    #[test]
    fn test_skeleton_power_pin_emits_bind_tap() {
        let supply = vec![SupplyPin {
            instance: "U1".to_string(),
            pin: "vcc".to_string(),
            kind: SupplyKind::Power,
        }];
        let s = build_skeleton("M", &parts(), &supply, &[]);
        assert!(
            s.contains("net VCC bind"),
            "expected a `net VCC bind` tap, got:\n{s}"
        );
    }

    #[test]
    fn test_skeleton_supply_pins_declare_nets_block() {
        let supply = vec![
            SupplyPin {
                instance: "U1".to_string(),
                pin: "gnd".to_string(),
                kind: SupplyKind::Ground,
            },
            SupplyPin {
                instance: "U1".to_string(),
                pin: "vcc".to_string(),
                kind: SupplyKind::Power,
            },
        ];
        let s = build_skeleton("M", &parts(), &supply, &[]);
        assert!(s.contains("nets {"));
        assert!(s.contains("GND: ground { symbol: gnd_flag }"));
        assert!(s.contains("VCC: power { symbol: power_flag }"));
    }

    #[test]
    fn test_skeleton_same_supply_kind_declares_net_once() {
        // Two ground pins across the fixture parts must share a single
        // `GND: ground { ... }` declaration, not one per pin.
        let supply = vec![
            SupplyPin {
                instance: "U1".to_string(),
                pin: "gnd".to_string(),
                kind: SupplyKind::Ground,
            },
            SupplyPin {
                instance: "U2".to_string(),
                pin: "gnd".to_string(),
                kind: SupplyKind::Ground,
            },
        ];
        let s = build_skeleton("M", &parts(), &supply, &[]);
        assert_eq!(s.matches("GND: ground").count(), 1);
        assert_eq!(s.matches("net GND bind").count(), 2);
    }

    #[test]
    fn test_skeleton_use_paths_emitted_before_module() {
        let use_paths = vec!["stdlib/parts/passive.alib".to_string()];
        let s = build_skeleton("M", &parts(), &[], &use_paths);
        assert!(s.contains("use \"stdlib/parts/passive.alib\"\n"));
        let use_idx = s.find("use \"stdlib").unwrap();
        let module_idx = s.find("module M {").unwrap();
        assert!(
            use_idx < module_idx,
            "use statement must precede the module block"
        );
    }

    #[test]
    fn test_skeleton_no_use_paths_omits_use_statements() {
        let s = build_skeleton("M", &parts(), &[], &[]);
        assert!(!s.contains("use \""));
    }

    #[test]
    fn test_stdlib_use_path_extracts_relative_path() {
        let data = json!({
            "source": "stdlib",
            "source_file": "/tmp/aelm-embedded-stdlib/stdlib/parts/passive.alib",
        });
        assert_eq!(
            stdlib_use_path(&data),
            Some("stdlib/parts/passive.alib".to_string())
        );
    }

    #[test]
    fn test_stdlib_use_path_none_for_non_stdlib_source() {
        let data = json!({
            "source": "project",
            "source_file": "/home/user/my-lib/parts.alib",
        });
        assert_eq!(stdlib_use_path(&data), None);
    }

    #[test]
    fn test_supply_kind_from_json_label_recognises_power_and_ground() {
        assert_eq!(
            SupplyKind::from_json_label("Power"),
            Some(SupplyKind::Power)
        );
        assert_eq!(
            SupplyKind::from_json_label("Ground"),
            Some(SupplyKind::Ground)
        );
    }

    #[test]
    fn test_supply_kind_from_json_label_ignores_non_supply_types() {
        assert_eq!(SupplyKind::from_json_label("Input"), None);
        assert_eq!(SupplyKind::from_json_label("Output"), None);
        assert_eq!(SupplyKind::from_json_label("Passive"), None);
    }
}
