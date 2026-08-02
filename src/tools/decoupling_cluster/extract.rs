//! JSON extraction from `aelm parse --json` / `aelm layout --json` output,
//! and the §14.5 point 4 decoupling-pin detection heuristic.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::cli_runner::AelmCli;
use crate::error::CliError;

use super::types::GridPoint;

// ── data acquisition (aelm layout --json / aelm parse --json) ─────────────

/// Parse source and return the JSON `data` object from `aelm layout --json`
/// (component placements + pin `world_position`, §14.6 "データソース").
/// Mirrors `advanced::parse_data`'s pattern but targets the `layout`
/// subcommand, whose output is the required data source for §14.1/§14.2 —
/// `aelm parse --json` carries no coordinates.
pub(crate) async fn layout_data(cli: &AelmCli, source: &str) -> Result<Value, CliError> {
    let env = cli
        .run_json(&["layout", "--stdin", "--json"], Some(source))
        .await?;
    Ok(env.get("data").cloned().unwrap_or(env))
}

/// Select the `parse --json` module matching `layout --json`'s selected
/// module.
///
/// `aelm parse --json` returns **every** module in the source (`data.
/// modules[]`), while `aelm layout --json` resolves exactly one (the "top"
/// module — `aelm_ir::find_top_module_index`, the entry point not
/// instantiated by any other module — unless `--module` narrows it). A
/// naive `modules[0]` (as `advanced::instance_types`/`connection_count`
/// use for the common single-module case) silently picks the wrong module
/// on multi-module files (e.g. `circuits/pochi-dio/mcu.aelm`, which has a
/// `Power` module ahead of the real `MCU` top module in source order) —
/// `detect_decoupling_clusters` cannot afford that, since `layout_json`'s
/// `world_position` values only make sense against the *matching* parse
/// module. Since `layout --json` does not label which module it picked,
/// this selects the module whose instance-name set has the greatest
/// overlap with `layout_json`'s placed component instance names.
pub(super) fn select_matching_module<'a>(
    parse_data: &'a Value,
    layout_data: &Value,
) -> Option<&'a Value> {
    let modules = parse_data.get("modules").and_then(Value::as_array)?;
    let layout_instance_names: std::collections::BTreeSet<&str> = layout_data
        .get("layout")
        .and_then(|l| l.get("components"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|c| c.get("instance_name").and_then(Value::as_str))
        .collect();

    modules.iter().max_by_key(|module| {
        module
            .get("instances")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|i| i.get("name").and_then(Value::as_str))
            .filter(|name| layout_instance_names.contains(name))
            .count()
    })
}

// ── §14.5/§14.6 detection: combining parse_data + layout_data ─────────────

/// A pin placed at a world position, with its owning instance's part name
/// (from `layout --json`'s `components[].part_name`).
#[derive(Debug, Clone)]
pub(super) struct LaidOutPin {
    pub(super) instance_name: String,
    #[allow(
        dead_code,
        reason = "kept for parity with layout JSON; not read yet by suggest.rs"
    )]
    pub(super) part_name: String,
    pub(super) pin_name: String,
    pub(super) world_position: GridPoint,
    pub(super) direction: String,
}

/// A pin's electrical type, keyed by `(part_name, pin_name)` (from
/// `parse --json`'s `parts[].pins[]`).
pub(super) type ElectricalTypeIndex = BTreeMap<(String, String), String>;

/// Extract `LaidOutPin` entries for every component in `layout --json`'s
/// `data.layout.components`.
pub(super) fn extract_laid_out_pins(layout_data: &Value) -> Vec<LaidOutPin> {
    let mut pins = Vec::new();
    let Some(components) = layout_data
        .get("layout")
        .and_then(|l| l.get("components"))
        .and_then(Value::as_array)
    else {
        return pins;
    };
    for comp in components {
        let (Some(instance_name), Some(part_name)) = (
            comp.get("instance_name").and_then(Value::as_str),
            comp.get("part_name").and_then(Value::as_str),
        ) else {
            continue;
        };
        let Some(comp_pins) = comp.get("pins").and_then(Value::as_array) else {
            continue;
        };
        for pin in comp_pins {
            let (Some(pin_name), Some(wp), Some(direction)) = (
                pin.get("name").and_then(Value::as_str),
                pin.get("world_position"),
                pin.get("direction").and_then(Value::as_str),
            ) else {
                continue;
            };
            let (Some(gx), Some(gy)) = (
                wp.get("grid_x").and_then(Value::as_i64),
                wp.get("grid_y").and_then(Value::as_i64),
            ) else {
                continue;
            };
            pins.push(LaidOutPin {
                instance_name: instance_name.to_string(),
                part_name: part_name.to_string(),
                pin_name: pin_name.to_string(),
                world_position: GridPoint::new(gx as i32, gy as i32),
                direction: direction.to_string(),
            });
        }
    }
    pins
}

/// Build the `(part_name, pin_name) -> electrical_type` index from
/// `parse --json`'s `data.parts[].pins[]`.
pub(super) fn extract_electrical_types(parse_data: &Value) -> ElectricalTypeIndex {
    let mut index = BTreeMap::new();
    let Some(parts) = parse_data.get("parts").and_then(Value::as_array) else {
        return index;
    };
    for part in parts {
        let Some(part_name) = part.get("name").and_then(Value::as_str) else {
            continue;
        };
        let Some(pins) = part.get("pins").and_then(Value::as_array) else {
            continue;
        };
        for pin in pins {
            if let (Some(pin_name), Some(elec)) = (
                pin.get("name").and_then(Value::as_str),
                pin.get("electrical_type").and_then(Value::as_str),
            ) {
                index.insert(
                    (part_name.to_string(), pin_name.to_string()),
                    elec.to_string(),
                );
            }
        }
    }
    index
}

/// Depth-first-walk every `BlockInstance` node under `container` (a module
/// or a `block_instances[]` entry), invoking `visit` on each node (the
/// container itself is NOT visited — only its `block_instances[]`
/// descendants, at every nesting depth).
///
/// t73.5 moved a self-contained rail bank's own capacitors, net taps, and
/// local `via:` wiring off the module's top-level `instances`/`net_taps`/
/// `connections` arrays and into each `block_instances[]` entry's own
/// `instances`/`net_tap_instances`/`connections` (`aelm_ir::BlockInstance`,
/// mirrored verbatim by `aelm parse --json`, confirmed by inspecting real
/// output against `circuits/pochi-dio/mcu.aelm`'s `IOVDD_DECOUPLING` bank).
/// Every extractor that reads one of those three module-level arrays must
/// also walk `block_instances[]` recursively (blocks can nest inside
/// blocks) or it silently sees zero data for any design that adopted the
/// self-contained rail bank pattern.
fn walk_block_instances<'a>(container: &'a Value, visit: &mut impl FnMut(&'a Value)) {
    let Some(blocks) = container.get("block_instances").and_then(Value::as_array) else {
        return;
    };
    for block in blocks {
        visit(block);
        walk_block_instances(block, visit);
    }
}

/// Instance name -> part (type) name, from the selected `parse --json`
/// module's `instances[]` (see [`select_matching_module`]), plus every
/// nested `block_instances[].instances[]` (t73.5 block-local part
/// instances, e.g. `IOVDD_DECOUPLING`'s `C1`-`C5`).
pub(super) fn extract_instance_types(module: &Value) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let mut collect = |container: &Value| {
        let Some(instances) = container.get("instances").and_then(Value::as_array) else {
            return;
        };
        for inst in instances {
            if let (Some(name), Some(ty)) = (
                inst.get("name").and_then(Value::as_str),
                inst.get("type_name").and_then(Value::as_str),
            ) {
                map.insert(name.to_string(), ty.to_string());
            }
        }
    };
    collect(module);
    walk_block_instances(module, &mut collect);
    map
}

/// `net_tap_name -> net_name`, from the selected `parse --json` module's
/// `net_taps[]` (see [`select_matching_module`]), plus every nested
/// `block_instances[].net_tap_instances[]` (t73.5 block-local net taps,
/// e.g. `IOVDD_DECOUPLING`'s `V_IOVDD`/`G_IOVDD`).
pub(super) fn extract_net_tap_nets(module: &Value) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let mut collect = |container: &Value| {
        for key in ["net_taps", "net_tap_instances"] {
            let Some(taps) = container.get(key).and_then(Value::as_array) else {
                continue;
            };
            for tap in taps {
                if let (Some(name), Some(net)) = (
                    tap.get("name").and_then(Value::as_str),
                    tap.get("net").and_then(Value::as_str),
                ) {
                    map.insert(name.to_string(), net.to_string());
                }
            }
        }
    };
    collect(module);
    walk_block_instances(module, &mut collect);
    map
}

/// `net_name -> electrical_type`, from the selected `parse --json`
/// module's `nets[]` (see [`select_matching_module`]).
pub(super) fn extract_net_electrical_types(module: &Value) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let Some(nets) = module.get("nets").and_then(Value::as_array) else {
        return map;
    };
    for net in nets {
        if let (Some(name), Some(elec)) = (
            net.get("name").and_then(Value::as_str),
            net.get("electrical_type").and_then(Value::as_str),
        ) {
            map.insert(name.to_string(), elec.to_string());
        }
    }
    map
}

/// Existing `bind` taps in the design, keyed by tap name:
/// `(net_name, radius)`. Non-`bind` (plain) net taps are excluded — they
/// never compete in `resolve_auto_bindings`' candidate pool (§14.1, mirrors
/// `net_tap_synth.rs::collect_bind_taps`' `tap.bind?` filter). From the
/// selected `parse --json` module's `net_taps[]` (see
/// [`select_matching_module`]), plus every nested
/// `block_instances[].net_tap_instances[]` (t73.5 block-local bind taps).
pub(super) fn extract_existing_bind_taps(module: &Value) -> BTreeMap<String, (String, f64)> {
    let mut map = BTreeMap::new();
    let mut collect = |container: &Value| {
        for key in ["net_taps", "net_tap_instances"] {
            let Some(taps) = container.get(key).and_then(Value::as_array) else {
                continue;
            };
            for tap in taps {
                let (Some(name), Some(net)) = (
                    tap.get("name").and_then(Value::as_str),
                    tap.get("net").and_then(Value::as_str),
                ) else {
                    continue;
                };
                let Some(bind) = tap.get("bind").filter(|b| !b.is_null()) else {
                    continue;
                };
                let radius = bind
                    .get("Radius")
                    .or_else(|| bind.get("AllInRadius"))
                    .and_then(Value::as_f64);
                if let Some(radius) = radius {
                    map.insert(name.to_string(), (net.to_string(), radius));
                }
            }
        }
    };
    collect(module);
    walk_block_instances(module, &mut collect);
    map
}

/// `already_connected` pin set (§14.1 branch (b)): every `(instance_name,
/// pin_name)` that appears anywhere in the selected module's
/// `connections[]` (either side).
pub(super) fn extract_already_connected_pins(
    module: &Value,
) -> std::collections::BTreeSet<(String, String)> {
    extract_connection_edges(module)
        .into_iter()
        .flat_map(|(a, b)| [a, b])
        .collect()
}

/// Undirected pin-adjacency edges from the selected `parse --json`
/// module's `connections[]` (see [`select_matching_module`]), plus every
/// nested `block_instances[].connections[]` (t73.5 block-local rail/via
/// wiring, e.g. `IOVDD_DECOUPLING`'s `V_IOVDD.pin -> C1.p1` rail taps):
/// `(instance_name, pin_name)` pairs wired directly to one another.
pub(super) fn extract_connection_edges(
    module: &Value,
) -> Vec<((String, String), (String, String))> {
    let mut edges = Vec::new();
    let mut collect = |container: &Value| {
        let Some(connections) = container.get("connections").and_then(Value::as_array) else {
            return;
        };
        for conn in connections {
            let froms = pin_refs(conn.get("from"));
            let tos = pin_refs(conn.get("to"));
            for f in &froms {
                for t in &tos {
                    edges.push((f.clone(), t.clone()));
                }
            }
        }
    };
    collect(module);
    walk_block_instances(module, &mut collect);
    edges
}

/// Decode a `Vec<PinRef>`-shaped JSON array (`[{"InstancePin": {...}}]`)
/// into `(instance_name, pin_name)` pairs, skipping non-`InstancePin`
/// variants (e.g. bundle refs) which decoupling detection does not target.
fn pin_refs(value: Option<&Value>) -> Vec<(String, String)> {
    let Some(arr) = value.and_then(Value::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|v| v.get("InstancePin"))
        .filter_map(|ip| {
            let instance_name = ip.get("instance_name").and_then(Value::as_str)?;
            let pin_name = ip.get("pin_name").and_then(Value::as_str)?;
            Some((instance_name.to_string(), pin_name.to_string()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A `module` JSON shaped like `aelm parse --json`'s real output for a
    /// t73.5 self-contained rail bank (`circuits/pochi-dio/mcu.aelm`'s
    /// `IOVDD_DECOUPLING`): one top-level instance (`U1`) plus one
    /// `block_instances[]` entry nesting its own `instances`,
    /// `net_tap_instances`, and `connections` — confirmed against real
    /// `aelm parse --json` output, not guessed.
    fn module_with_block_local_bank() -> Value {
        json!({
            "instances": [
                { "name": "U1", "type_name": "RP2350A" }
            ],
            "net_taps": [],
            "connections": [],
            "block_instances": [
                {
                    "name": "IOVDD_DECOUPLING",
                    "instances": [
                        { "name": "C1", "type_name": "Capacitor" }
                    ],
                    "net_tap_instances": [
                        {
                            "name": "V_IOVDD",
                            "net": "VCC_3V3",
                            "bind": { "Radius": 48.0 }
                        },
                        {
                            "name": "G_IOVDD",
                            "net": "GND",
                            "bind": { "Radius": 33.0 }
                        }
                    ],
                    "connections": [
                        {
                            "from": [{ "InstancePin": { "instance_name": "V_IOVDD", "pin_name": "pin" } }],
                            "to": [{ "InstancePin": { "instance_name": "C1", "pin_name": "p1" } }]
                        }
                    ]
                }
            ]
        })
    }

    #[test]
    fn test_extract_instance_types_includes_block_local_instances() {
        let module = module_with_block_local_bank();
        let types = extract_instance_types(&module);
        assert_eq!(types.get("U1").map(String::as_str), Some("RP2350A"));
        assert_eq!(
            types.get("C1").map(String::as_str),
            Some("Capacitor"),
            "block-local instance C1 (nested under block_instances[].instances) must be found"
        );
    }

    #[test]
    fn test_extract_net_tap_nets_includes_block_local_net_taps() {
        let module = module_with_block_local_bank();
        let nets = extract_net_tap_nets(&module);
        assert_eq!(
            nets.get("V_IOVDD").map(String::as_str),
            Some("VCC_3V3"),
            "block-local net tap V_IOVDD (nested under block_instances[].net_tap_instances) \
             must be found"
        );
        assert_eq!(nets.get("G_IOVDD").map(String::as_str), Some("GND"));
    }

    #[test]
    fn test_extract_existing_bind_taps_includes_block_local_bind_taps() {
        let module = module_with_block_local_bank();
        let taps = extract_existing_bind_taps(&module);
        assert_eq!(
            taps.get("V_IOVDD"),
            Some(&("VCC_3V3".to_string(), 48.0)),
            "block-local bind tap V_IOVDD must resolve its net + radius"
        );
        assert_eq!(taps.get("G_IOVDD"), Some(&("GND".to_string(), 33.0)));
    }

    #[test]
    fn test_extract_connection_edges_includes_block_local_connections() {
        let module = module_with_block_local_bank();
        let edges = extract_connection_edges(&module);
        assert!(
            edges.contains(&(
                ("V_IOVDD".to_string(), "pin".to_string()),
                ("C1".to_string(), "p1".to_string())
            )),
            "block-local connection V_IOVDD.pin -> C1.p1 (nested under \
             block_instances[].connections) must be found; got {edges:?}"
        );
    }

    #[test]
    fn test_extract_functions_recurse_into_doubly_nested_block_instances() {
        // Blocks can nest inside blocks (aelm_ir::BlockInstance.block_instances
        // is itself recursive) — the walk must not stop at depth 1.
        let module = json!({
            "instances": [],
            "net_taps": [],
            "connections": [],
            "block_instances": [
                {
                    "name": "OUTER",
                    "instances": [],
                    "net_tap_instances": [],
                    "connections": [],
                    "block_instances": [
                        {
                            "name": "INNER",
                            "instances": [
                                { "name": "C_DEEP", "type_name": "Capacitor" }
                            ],
                            "net_tap_instances": [],
                            "connections": []
                        }
                    ]
                }
            ]
        });
        let types = extract_instance_types(&module);
        assert_eq!(
            types.get("C_DEEP").map(String::as_str),
            Some("Capacitor"),
            "an instance two levels deep inside nested block_instances must still be found"
        );
    }

    #[test]
    fn test_extract_functions_return_empty_for_module_without_block_instances() {
        // No block_instances key at all (a plain module) must not panic and
        // must behave exactly as before this change for top-level-only data.
        let module = json!({
            "instances": [{ "name": "U1", "type_name": "RP2350A" }],
            "net_taps": [{ "name": "G1", "net": "GND" }],
            "connections": []
        });
        assert_eq!(
            extract_instance_types(&module)
                .get("U1")
                .map(String::as_str),
            Some("RP2350A")
        );
        assert_eq!(
            extract_net_tap_nets(&module).get("G1").map(String::as_str),
            Some("GND")
        );
    }
}
