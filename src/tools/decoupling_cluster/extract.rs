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

/// Instance name -> part (type) name, from the selected `parse --json`
/// module's `instances[]` (see [`select_matching_module`]).
pub(super) fn extract_instance_types(module: &Value) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let Some(instances) = module.get("instances").and_then(Value::as_array) else {
        return map;
    };
    for inst in instances {
        if let (Some(name), Some(ty)) = (
            inst.get("name").and_then(Value::as_str),
            inst.get("type_name").and_then(Value::as_str),
        ) {
            map.insert(name.to_string(), ty.to_string());
        }
    }
    map
}

/// `net_tap_name -> net_name`, from the selected `parse --json` module's
/// `net_taps[]` (see [`select_matching_module`]).
pub(super) fn extract_net_tap_nets(module: &Value) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let Some(taps) = module.get("net_taps").and_then(Value::as_array) else {
        return map;
    };
    for tap in taps {
        if let (Some(name), Some(net)) = (
            tap.get("name").and_then(Value::as_str),
            tap.get("net").and_then(Value::as_str),
        ) {
            map.insert(name.to_string(), net.to_string());
        }
    }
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
/// [`select_matching_module`]).
pub(super) fn extract_existing_bind_taps(module: &Value) -> BTreeMap<String, (String, f64)> {
    let mut map = BTreeMap::new();
    let Some(taps) = module.get("net_taps").and_then(Value::as_array) else {
        return map;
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
/// module's `connections[]` (see [`select_matching_module`]):
/// `(instance_name, pin_name)` pairs wired directly to one another.
pub(super) fn extract_connection_edges(
    module: &Value,
) -> Vec<((String, String), (String, String))> {
    let mut edges = Vec::new();
    let Some(connections) = module.get("connections").and_then(Value::as_array) else {
        return edges;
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
