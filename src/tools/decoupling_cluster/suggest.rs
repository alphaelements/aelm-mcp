//! Cluster grouping, complementary-net pairing, and the
//! `detect_decoupling_clusters` orchestrator (§14.5/§14.6). Pure coordinate
//! math lives in [`super::geometry`] (500-line file limit).

use std::collections::BTreeMap;

use serde_json::Value;

use crate::cli_runner::AelmCli;
use crate::error::CliError;

use super::design_index::DesignIndex;
use super::detect::{find_decoupling_pins, resolve_pin_net, DecouplingPin};
use super::extract::{
    extract_connection_edges, extract_laid_out_pins, layout_data, select_matching_module,
    LaidOutPin,
};
use super::geometry::{
    cluster_cap_positions, component_position, compute_net_leg, orientation_for, NetLeg, NetLegSpec,
};
use super::separation::BindTapEntry;
use super::types::{
    ClusterKey, ClusterParams, ClusterSuggestion, DecouplingRail, DecouplingRailBank, GridPoint,
    PinRef, RoutedConnection, SharedTap,
};
use super::wrapper::build_shape_none_wrapper;

/// A leg pair's `(shared_taps, cap_to_tap_connections)` result — the same
/// shape [`both_legs_atomic`] and its two call-site helpers each return.
type LegWiring = (BTreeMap<String, SharedTap>, Vec<(String, String)>);

/// Look up a laid-out pin's `world_position` + `direction` by
/// `(instance_name, pin_name)`.
pub(super) fn find_pin<'a>(
    pins: &'a [LaidOutPin],
    instance_name: &str,
    pin_name: &str,
) -> Option<&'a LaidOutPin> {
    pins.iter()
        .find(|p| p.instance_name == instance_name && p.pin_name == pin_name)
}

/// Group [`DecouplingPin`]s by their §14.1 `ClusterKey` (`(parent_instance,
/// net_name)`), preserving discovery order per key for deterministic output.
fn group_by_cluster_key(pins: &[DecouplingPin]) -> BTreeMap<ClusterKey, Vec<&DecouplingPin>> {
    let mut groups: BTreeMap<ClusterKey, Vec<&DecouplingPin>> = BTreeMap::new();
    for pin in pins {
        groups
            .entry((pin.parent_instance.clone(), pin.net_name.clone()))
            .or_default()
            .push(pin);
    }
    groups
}

/// Resolve the cap-row edge for a set of same-`ClusterKey` decoupling pins
/// (§14.2 "1クラスタ1対象ピンの場合、そのピンが存在する辺がそのまま
/// 選ばれる". Multiple pins on different edges: majority vote, tie ->
/// Right, §14.2 point 1), and return the representative pin on that edge.
fn pick_representative<'a>(
    pins: &[&DecouplingPin],
    laid_out_pins: &'a [LaidOutPin],
) -> Option<(&'static str, &'a LaidOutPin)> {
    let mut edge_votes: BTreeMap<&str, usize> = BTreeMap::new();
    let mut resolved_pins = Vec::new();
    for p in pins {
        let laid = find_pin(laid_out_pins, &p.parent_instance, &p.parent_pin)?;
        *edge_votes.entry(laid.direction.as_str()).or_insert(0) += 1;
        resolved_pins.push(laid);
    }
    let max_votes = *edge_votes.values().max()?;
    let mut tied: Vec<&str> = edge_votes
        .iter()
        .filter(|(_, v)| **v == max_votes)
        .map(|(k, _)| *k)
        .collect();
    tied.sort_unstable();
    let suggested_edge: &'static str = if tied.contains(&"Right") {
        "Right"
    } else {
        match tied[0] {
            "Left" => "Left",
            "Up" => "Up",
            "Down" => "Down",
            _ => "Right",
        }
    };
    let representative = resolved_pins
        .into_iter()
        .find(|p| p.direction == suggested_edge)?;
    Some((suggested_edge, representative))
}

/// Find `parent_instance`'s complementary net for `primary_net_elec`
/// (`Power` <-> `Ground`) and a representative pin on it, per §14.3 "危険性
/// （MUST）": every synthesized bypass capacitor must have both legs wired
/// to a real net, never a single dangling leg.
///
/// Two resolution paths, tried in order:
/// 1. **Sibling cluster** (preferred): another `(parent_instance, *)` entry
///    already exists in `groups` whose net has the opposite electrical type
///    — reuses that group's own representative pin/edge so both legs of the
///    resulting suggestion agree with what `find_decoupling_pins` actually
///    detected.
/// 2. **Structural fallback**: no sibling cluster was detected (e.g.
///    `mcu.aelm`'s `U1.gnd_N`, wired straight to a tap with no capacitor in
///    between — §14.5 point 4's cap-adjacency heuristic never fires for it,
///    but the pin still has a resolvable net). Walks every other-electrical-
///    type pin on the same part via [`resolve_pin_net`].
///
/// Returns `None` if neither path resolves a net — the caller then cannot
/// synthesize a two-legged bypass cap for this cluster at all (§14.3 MUST:
/// no capacitor suggestion is safe to emit if only one leg has a
/// destination).
///
/// Complementary-leg resolution + what it supersedes, split by CERTAINTY:
/// `superseded_capacitor` is always replaced (a synthesized cap always
/// stands in for it), `superseded_tap_if_separation_ok` is only removed by
/// the caller once `comp_leg.separation_ok` is known — see
/// [`superseded_instances_for`]'s doc comment for why the tap's removal is
/// conditional.
///
/// `existing_tap`, when `Some`, means the pin is ALREADY wired straight to
/// this tap (`detect::resolve_pin_net`'s direct-tap case) — the caller MUST
/// reuse this exact tap (never propose a new `cluster_tap_*` under a
/// different name), since nothing else supersedes the pin's only path to
/// its net (t53.2 rework round 4 BLOCKER: proposing a second, differently-
/// named tap while leaving the pin `already_connected` to the first one
/// means the new tap can never bind anything — `W_BIND_EMPTY`).
struct ComplementaryNet {
    net_name: String,
    pin_name: String,
    pin_pos: GridPoint,
    edge: &'static str,
    superseded_capacitor: Vec<String>,
    superseded_tap_if_separation_ok: Vec<String>,
    existing_tap: Option<String>,
}

fn find_complementary_net(
    parent_instance: &str,
    primary_net_elec: Option<&str>,
    groups: &BTreeMap<ClusterKey, Vec<&DecouplingPin>>,
    laid_out_pins: &[LaidOutPin],
    edges: &[((String, String), (String, String))],
    design: &DesignIndex,
) -> Option<ComplementaryNet> {
    let complementary_elec = match primary_net_elec {
        Some("Power") => "Ground",
        Some("Ground") => "Power",
        _ => return None,
    };

    // Path 1: sibling cluster on the same parent with the opposite
    // electrical type. Its own `DecouplingPin`s carry the existing
    // capacitor/tap this leg's suggestion supersedes.
    for ((sib_parent, sib_net), sib_pins) in groups {
        if sib_parent != parent_instance {
            continue;
        }
        if design.net_electrical_types.get(sib_net).map(String::as_str) != Some(complementary_elec)
        {
            continue;
        }
        let (edge, representative) = pick_representative(sib_pins, laid_out_pins)?;
        return Some(ComplementaryNet {
            net_name: sib_net.clone(),
            pin_name: representative.pin_name.clone(),
            pin_pos: representative.world_position,
            edge,
            superseded_capacitor: superseded_instances_for(sib_pins, false),
            superseded_tap_if_separation_ok: superseded_taps_for(sib_pins),
            existing_tap: None,
        });
    }

    // Path 2: structural resolution via any other same-part pin of the
    // complementary electrical type. No capacitor detected on this leg
    // (§14.5 point 4's cap-adjacency heuristic never fired for it, e.g.
    // `mcu.aelm`'s `U1.gnd_N` wired straight to a tap).
    let part_name = design.instance_types.get(parent_instance)?;
    for ((pn, pin_name), elec) in &design.electrical_types {
        if pn != part_name || elec != complementary_elec {
            continue;
        }
        if let Some((net_name, existing_tap)) = resolve_pin_net(
            parent_instance,
            pin_name,
            &design.instance_types,
            &design.net_tap_nets,
            edges,
        ) {
            // `continue`, not `?`: a part-definition pin that has no entry in
            // `laid_out_pins` (the two indexes come from different sources —
            // `parts[].pins[]` vs `layout.components[].pins[]`) must only
            // disqualify THIS candidate pin, never abandon the whole search
            // and drop the leg. `?` here would return None from the entire
            // function on the first unplaced candidate.
            let Some(laid) = find_pin(laid_out_pins, parent_instance, pin_name) else {
                continue;
            };
            let edge: &'static str = match laid.direction.as_str() {
                "Left" => "Left",
                "Up" => "Up",
                "Down" => "Down",
                _ => "Right",
            };
            return Some(ComplementaryNet {
                net_name,
                pin_name: pin_name.clone(),
                pin_pos: laid.world_position,
                edge,
                superseded_capacitor: Vec::new(),
                superseded_tap_if_separation_ok: Vec::new(),
                existing_tap,
            });
        }

        // Path 3 (t73.5): Path 2 only sees pins with an explicit
        // `connections{}` edge. A t73.5 self-contained rail bank's IC pins
        // (e.g. `mcu.aelm`'s `U1.gnd_1`-`gnd_4`) resolve their net PURELY
        // via `net_tap_synth`'s radius-based auto-bind — no edge names them
        // at all, so `resolve_pin_net` always returns `None` for them and
        // this leg would otherwise be dropped entirely (empty
        // `shared_taps`), even though `aelm check` resolves every one of
        // them today. Try every complementary-electrical-type net in turn
        // (mirrors `check_cluster_separation`'s per-net radius match, the
        // same "nearest bind tap wins" rule the real auto-bind pipeline
        // uses) before giving up on this pin.
        for net_name in design
            .net_electrical_types
            .iter()
            .filter(|(_, e)| e.as_str() == complementary_elec)
            .map(|(net, _)| net.clone())
        {
            let Some(existing_tap) = super::detect::resolve_pin_net_via_bind(
                parent_instance,
                pin_name,
                &net_name,
                &design.existing_bind_taps,
                laid_out_pins,
            ) else {
                continue;
            };
            // `continue`, not `?` — see the identical note in Path 2 above.
            let Some(laid) = find_pin(laid_out_pins, parent_instance, pin_name) else {
                continue;
            };
            let edge: &'static str = match laid.direction.as_str() {
                "Left" => "Left",
                "Up" => "Up",
                "Down" => "Down",
                _ => "Right",
            };
            return Some(ComplementaryNet {
                net_name,
                pin_name: pin_name.clone(),
                pin_pos: laid.world_position,
                edge,
                superseded_capacitor: Vec::new(),
                superseded_tap_if_separation_ok: Vec::new(),
                existing_tap: Some(existing_tap),
            });
        }
    }
    None
}

/// Collect the distinct `superseded_capacitor` + `superseded_tap` instance
/// names across a group of same-`ClusterKey` [`DecouplingPin`]s (§14.3
/// "危険性 MUST" — every pin in the group shares one synthesized cap row,
/// so all of their pre-existing manual wiring must be removed together).
///
/// `include_tap` gates whether each pin's `superseded_tap` is included:
/// the OLD capacitor is always replaced by the suggestion's synthesized
/// `cluster_cap_*` (so it is always superseded), but the OLD tap is only
/// superseded when this leg's NEW `shared_taps` entry actually replaces it
/// (`separation_ok` held). When separation failed and the leg falls back
/// to §14.3(b) (wiring the cap leg straight to the IC pin), the IC pin
/// still needs a real supply source — the old tap must stay, or the pin
/// loses its only net connection (`DRC-E002`).
fn superseded_instances_for(pins: &[&DecouplingPin], include_tap: bool) -> Vec<String> {
    let mut names: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for p in pins {
        names.insert(p.superseded_capacitor.clone());
        if include_tap {
            if let Some(tap) = &p.superseded_tap {
                names.insert(tap.clone());
            }
        }
    }
    names.into_iter().collect()
}

/// Just the `superseded_tap` names across a group of pins (no capacitor),
/// for the "include only if this leg's `separation_ok` held" case — see
/// [`ComplementaryNet::superseded_tap_if_separation_ok`].
fn superseded_taps_for(pins: &[&DecouplingPin]) -> Vec<String> {
    pins.iter()
        .filter_map(|p| p.superseded_tap.clone())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// Resolve the primary leg's [`NetLeg`] and fold it into a per-net tap
/// accumulator for the complementary leg's OWN separation check to compete
/// against (intra-suggestion consistency — the same §14.1 "設計全体に存在
/// する" rule applies to a suggestion's own two legs, not just across
/// sibling suggestions). Split out of `build_cluster_suggestion` to stay
/// under clippy's function-length lint.
#[allow(
    clippy::too_many_arguments,
    reason = "one leg's full context, no natural sub-struct"
)]
fn resolve_primary_leg(
    parent_instance: &str,
    net_name: &str,
    representative: &LaidOutPin,
    suggested_edge: &'static str,
    primary_tap_name: &str,
    params: ClusterParams,
    laid_out_pins: &[LaidOutPin],
    design: &DesignIndex,
    proposed_taps_by_net: &BTreeMap<String, Vec<BindTapEntry>>,
) -> (NetLeg, BTreeMap<String, Vec<BindTapEntry>>) {
    let primary_leg = compute_net_leg(
        &NetLegSpec {
            parent_instance,
            net_name,
            target_pin_name: &representative.pin_name,
            target_pin_pos: representative.world_position,
            suggested_edge,
            tap_name: primary_tap_name,
        },
        params,
        laid_out_pins,
        design,
        proposed_taps_by_net,
    );

    let mut with_primary_leg = proposed_taps_by_net.clone();
    if primary_leg.separation_ok {
        with_primary_leg
            .entry(net_name.to_string())
            .or_default()
            .push((
                primary_tap_name.to_string(),
                primary_leg.tap_place,
                primary_leg.bind_radius,
            ));
    }
    (primary_leg, with_primary_leg)
}

/// Build `(shared_taps, cap_to_tap_connections)` for the case where the
/// complementary leg reuses a PRE-EXISTING tap verbatim
/// (`comp.existing_tap` is `Some` — `resolve_pin_net`'s direct-tap case)
/// rather than proposing a new synthesized `cluster_tap_*`. Split out of
/// `build_cluster_suggestion` to stay under clippy's function-length lint.
///
/// `existing_tap` may or may not itself be a `bind` tap (`net_tap_nets`
/// covers both) — only a `bind` tap has meaningful `shared_taps` geometry
/// (position + radius); a plain `net <NAME> place:` tap has no radius at
/// all and is simply wired to directly. Either way nothing about
/// `existing_tap` is superseded (it is being reused, not replaced) and no
/// separation re-check is needed: the tap already exists in the file and
/// was presumably placed deliberately.
#[allow(
    clippy::too_many_arguments,
    reason = "one leg's full context, no natural sub-struct"
)]
fn build_leg_with_existing_complementary_tap(
    parent_instance: &str,
    net_name: &str,
    primary_leg: &NetLeg,
    primary_tap_name: &str,
    primary_superseded_tap: Option<&str>,
    comp: &ComplementaryNet,
    existing_tap: &str,
    design: &DesignIndex,
    laid_out_pins: &[LaidOutPin],
    num_caps: usize,
) -> LegWiring {
    let mut shared_taps = BTreeMap::new();
    if primary_leg.separation_ok {
        shared_taps.insert(
            primary_leg.net_name.clone(),
            SharedTap {
                tap_position: (primary_leg.tap_place.grid_x, primary_leg.tap_place.grid_y),
                bind_radius: primary_leg.bind_radius,
            },
        );
    }
    if let Some((existing_pos, existing_radius)) =
        design.existing_bind_tap_geometry(existing_tap, laid_out_pins)
    {
        shared_taps.insert(
            comp.net_name.clone(),
            SharedTap {
                tap_position: (existing_pos.grid_x, existing_pos.grid_y),
                bind_radius: existing_radius,
            },
        );
    }

    let mut cap_to_tap_connections = Vec::with_capacity(num_caps * 2 + 1);
    for n in 0..num_caps {
        let cap_name = format!("cluster_cap_{parent_instance}_{net_name}_{n}");
        cap_to_tap_connections.push((
            format!("{cap_name}.p1"),
            leg_destination(primary_leg, primary_tap_name, primary_superseded_tap),
        ));
        cap_to_tap_connections.push((format!("{cap_name}.p2"), format!("{existing_tap}.pin")));
    }
    // §14.3(b) "タップ⇔IC本体ピンのすべてを明示配線": when the PRIMARY leg
    // fell back to a pre-existing tap (its own separation check failed),
    // that tap's OWN wire to the IC pin must be (re-)stated too — see
    // `both_legs_atomic`'s doc comment for why (the superseded capacitor
    // that used to carry it is gone).
    if !primary_leg.separation_ok {
        if let Some(existing_primary_tap) = primary_superseded_tap {
            cap_to_tap_connections.push((
                format!("{existing_primary_tap}.pin"),
                format!(
                    "{}.{}",
                    primary_leg.target_pin.instance_name, primary_leg.target_pin.pin_name
                ),
            ));
        }
    }
    (shared_taps, cap_to_tap_connections)
}

/// Build `(shared_taps, cap_to_tap_connections)` for the case where the
/// complementary leg proposes a NEW synthesized `cluster_tap_*` (no
/// pre-existing direct tap to reuse — `comp.existing_tap` is `None`). Split
/// out of `build_cluster_suggestion` to stay under clippy's function-length
/// lint. Returns the leg's own extra `superseded_instances` (its own tap,
/// gated on its own `separation_ok`) for the caller to fold in, since this
/// function does not own that accumulator.
#[allow(
    clippy::too_many_arguments,
    reason = "one leg's full context, no natural sub-struct"
)]
fn build_leg_with_synthesized_complementary_tap(
    parent_instance: &str,
    net_name: &str,
    primary_leg: &NetLeg,
    primary_tap_name: &str,
    primary_superseded_tap: Option<&str>,
    comp: &ComplementaryNet,
    params: ClusterParams,
    laid_out_pins: &[LaidOutPin],
    design: &DesignIndex,
    with_primary_leg: &BTreeMap<String, Vec<BindTapEntry>>,
    num_caps: usize,
) -> (LegWiring, Vec<String>) {
    let comp_tap_name = format!("cluster_tap_{parent_instance}_{}", comp.net_name);
    // §14.1 MAJOR (rework round 2): if an earlier sibling cluster on this
    // SAME parent already proposed a tap under this exact name (e.g. two
    // power-net clusters on one IC sharing the same GND complementary
    // net), reuse that already-accepted tap's geometry verbatim instead of
    // re-deriving a second, possibly differently-positioned candidate
    // under the same name — a shared complementary net gets exactly ONE
    // tap per parent instance, never two colliding instances with the
    // same name.
    let comp_leg = reuse_or_compute_leg(
        &comp_tap_name,
        &comp.net_name,
        &NetLegSpec {
            parent_instance,
            net_name: &comp.net_name,
            target_pin_name: &comp.pin_name,
            target_pin_pos: comp.pin_pos,
            suggested_edge: comp.edge,
            tap_name: &comp_tap_name,
        },
        params,
        laid_out_pins,
        design,
        with_primary_leg,
    );
    // Same rule as the primary leg: the complementary leg's own superseded
    // tap is only removed when ITS separation check held (a real
    // `shared_taps` replacement exists); otherwise the §14.3(b) fallback
    // wire reuses that tap.
    let extra_superseded = if comp_leg.separation_ok {
        comp.superseded_tap_if_separation_ok.clone()
    } else {
        Vec::new()
    };
    let result = both_legs_atomic(
        parent_instance,
        net_name,
        primary_leg,
        primary_tap_name,
        primary_superseded_tap,
        &comp_leg,
        &comp_tap_name,
        comp.superseded_tap_if_separation_ok
            .first()
            .map(String::as_str),
        num_caps,
    );
    (result, extra_superseded)
}

/// Compute a [`NetLeg`] for `spec`, UNLESS `tap_name` already appears in
/// `proposed_taps` (an earlier sibling cluster on the same parent instance
/// already proposed a tap under this exact name — §14.1 MAJOR, rework round
/// 2): in that case, reuse the already-accepted tap's position/radius
/// verbatim (`separation_ok = true`, since it was already accepted once)
/// rather than re-deriving a second, possibly differently-positioned
/// candidate under the same name. This is what makes a shared
/// complementary-net tap (e.g. two power-net clusters on one IC both
/// resolving to the same GND tap) a single physical instance instead of two
/// colliding proposals.
#[allow(
    clippy::too_many_arguments,
    reason = "one net-scoped + one cross-net accumulator, no natural sub-struct"
)]
fn reuse_or_compute_leg(
    tap_name: &str,
    net_name: &str,
    spec: &NetLegSpec<'_>,
    params: ClusterParams,
    laid_out_pins: &[LaidOutPin],
    design: &DesignIndex,
    proposed_taps_by_net: &BTreeMap<String, Vec<BindTapEntry>>,
) -> NetLeg {
    let already_proposed = proposed_taps_by_net
        .get(net_name)
        .into_iter()
        .flatten()
        .find(|(name, _, _)| name == tap_name);
    if let Some((_, tap_place, bind_radius)) = already_proposed {
        return NetLeg {
            net_name: net_name.to_string(),
            target_pin: PinRef {
                instance_name: spec.parent_instance.to_string(),
                pin_name: spec.target_pin_name.to_string(),
            },
            tap_place: *tap_place,
            bind_radius: *bind_radius,
            separation_ok: true,
        };
    }
    compute_net_leg(spec, params, laid_out_pins, design, proposed_taps_by_net)
}

/// Resolve `cap_positions` for one cluster suggestion: empty when no
/// capacitor was synthesized (`cap_to_tap_connections` empty, no
/// complementary net resolvable — the "1 cap row per synthesized cap"
/// geometry has nothing to place a row for); otherwise the §14.2 cap-row
/// placement, advanced past any earlier same-`(parent_instance,
/// suggested_edge)` sibling row via `cap_row_sibling_counts`. Split out of
/// `build_cluster_suggestion` to stay under clippy's function-length lint.
#[allow(
    clippy::too_many_arguments,
    reason = "one cap-row placement call's full context, no natural sub-struct"
)]
fn resolve_cap_positions(
    cap_to_tap_connections: &[(String, String)],
    parent_instance: &str,
    suggested_edge: &'static str,
    ic_center: GridPoint,
    representative: &LaidOutPin,
    params: ClusterParams,
    cap_row_sibling_counts: &BTreeMap<(String, String), usize>,
    num_caps: usize,
) -> Vec<(i32, i32)> {
    if cap_to_tap_connections.is_empty() {
        return Vec::new();
    }
    let sibling_index = *cap_row_sibling_counts
        .get(&(parent_instance.to_string(), suggested_edge.to_string()))
        .unwrap_or(&0);
    cluster_cap_positions(
        ic_center,
        representative,
        suggested_edge,
        params,
        sibling_index,
        num_caps,
    )
}

/// Build the conventional top-power/bottom-return rail contract for a row of
/// vertical capacitors.  The `via` points are deliberately part of the
/// electrical connection; the renderer's Steiner router consumes all of
/// them as one net and emits rails plus junction dots.
fn build_rail_bank(
    primary_net: &str,
    complementary_net: Option<&str>,
    cap_positions: &[(i32, i32)],
    cap_to_tap_connections: &[(String, String)],
) -> Option<DecouplingRailBank> {
    let complementary_net = complementary_net?;
    // A fallback leg that explicitly reaches an IC pin cannot satisfy the
    // bank contract (no long cap-to-IC wire), so leave this optional field
    // absent rather than advertising a partially rail-routed suggestion.
    if cap_to_tap_connections
        .iter()
        .any(|(from, _)| !matches!(from.rsplit('.').next(), Some("p1" | "p2")))
    {
        return None;
    }
    let &(first_x, row_y) = cap_positions.first()?;
    if cap_positions.iter().any(|(_, y)| *y != row_y) {
        return None;
    }
    let last_x = cap_positions.last()?.0;
    let power_y = row_y - 1;
    let return_y = row_y + 1;
    let power_junctions = cap_positions
        .iter()
        .map(|(x, _)| GridPoint::new(*x, power_y))
        .collect();
    let return_junctions = cap_positions
        .iter()
        .map(|(x, _)| GridPoint::new(*x, return_y))
        .collect();
    let center_x = (first_x + last_x) / 2;
    let routed_connections = cap_to_tap_connections
        .iter()
        .filter_map(|(from, to)| {
            let (cap_name, pin) = from.rsplit_once('.')?;
            // The generated names include the parent/net prefix, so find by
            // trailing index rather than duplicating that naming logic here.
            let index = cap_name.rsplit('_').next()?.parse::<usize>().ok()?;
            let (x, _y) = *cap_positions.get(index)?;
            let rail_y = match pin {
                "p1" => power_y,
                "p2" => return_y,
                _ => return None,
            };
            Some(RoutedConnection {
                from: from.clone(),
                to: to.clone(),
                via: vec![GridPoint::new(x, rail_y), GridPoint::new(center_x, rail_y)],
            })
        })
        .collect::<Vec<_>>();
    if routed_connections.len() != cap_to_tap_connections.len() {
        return None;
    }
    Some(DecouplingRailBank {
        orientation: "horizontal".to_string(),
        capacitor_rotation: 90,
        power_rail: DecouplingRail {
            net_name: primary_net.to_string(),
            start: GridPoint::new(first_x, power_y),
            end: GridPoint::new(last_x, power_y),
            junctions: power_junctions,
        },
        return_rail: DecouplingRail {
            net_name: complementary_net.to_string(),
            start: GridPoint::new(first_x, return_y),
            end: GridPoint::new(last_x, return_y),
            junctions: return_junctions,
        },
        routed_connections,
    })
}

/// Build one [`ClusterSuggestion`] for a `(parent_instance, net_name)`
/// cluster key, or `None` if the required pin/component data cannot be
/// resolved from `layout --json` (defensive — a cluster whose IC pins are
/// not laid out cannot be suggested).
///
/// The number of capacitors is the number of detected pins in the cluster.
/// This makes a multi-pin power domain a real bank rather than a single
/// isolated capacitor suggestion.
///
/// §14.3 "危険性（MUST）": every synthesized capacitor must have BOTH legs
/// wired atomically. `key`'s net is paired with its
/// [`find_complementary_net`] result — if found, `shared_taps` may carry
/// entries for *both* nets (when `check_cluster_separation` allows each),
/// and every `cap_to_tap_connections` entry always includes both `.p1`
/// (primary net) and `.p2` (complementary net) for each synthesized cap,
/// falling back per-leg to §14.3(b) explicit IC-pin wiring wherever that
/// leg's own separation check fails. If no complementary net can be
/// resolved at all, no capacitor is synthesized (§14.3 MUST: never a
/// single-leg suggestion) — the caller still gets the primary net's tap
/// geometry (for reference) but with `cap_positions`/`cap_to_tap_
/// connections` empty.
///
/// `proposed_taps` is the running cross-cluster accumulator (§14.1 "他ピン
///側"/"設計全体に存在する" taps, rework round 2 BLOCKER) — every tap this
/// or an earlier sibling suggestion in the same `detect_from_json` run has
/// already had `separation_ok` hold for. `detect_from_json` extends it with
/// this call's own accepted taps after this function returns.
///
/// `cap_row_sibling_counts` (§14.1 MAJOR, rework round 2) maps
/// `(parent_instance, suggested_edge) -> count of earlier clusters already
/// emitted for that same pair` — used to advance this cluster's cap row so
/// it never coincides with a sibling's (see [`geometry::cluster_cap_positions`]'s
/// `sibling_index`).
#[allow(
    clippy::too_many_arguments,
    reason = "grouped params via ClusterParams; the remaining arguments each have independent per-call-site values with no natural sub-struct"
)]
fn build_cluster_suggestion(
    key: &ClusterKey,
    pins: &[&DecouplingPin],
    groups: &BTreeMap<ClusterKey, Vec<&DecouplingPin>>,
    laid_out_pins: &[LaidOutPin],
    layout_json: &Value,
    edges: &[((String, String), (String, String))],
    params: ClusterParams,
    design: &DesignIndex,
    proposed_taps_by_net: &BTreeMap<String, Vec<BindTapEntry>>,
    cap_row_sibling_counts: &BTreeMap<(String, String), usize>,
) -> Option<ClusterSuggestion> {
    let (parent_instance, net_name) = key;
    let num_caps = pins.len().max(1);
    let decoupling_pins: Vec<String> = pins
        .iter()
        .map(|p| format!("{}.{}", p.parent_instance, p.parent_pin))
        .collect();

    let (suggested_edge, representative) = pick_representative(pins, laid_out_pins)?;
    let ic_center = component_position(layout_json, parent_instance)?;

    let primary_tap_name = format!("cluster_tap_{parent_instance}_{net_name}");
    let (primary_leg, with_primary_leg) = resolve_primary_leg(
        parent_instance,
        net_name,
        representative,
        suggested_edge,
        &primary_tap_name,
        params,
        laid_out_pins,
        design,
        proposed_taps_by_net,
    );

    let primary_elec = design
        .net_electrical_types
        .get(net_name)
        .map(String::as_str);
    let complementary = find_complementary_net(
        parent_instance,
        primary_elec,
        groups,
        laid_out_pins,
        edges,
        design,
    );

    // Primary leg's superseded capacitor is always replaced; its superseded
    // tap only when this leg's OWN separation check held (otherwise the
    // fallback wire reuses that tap to remain the pin's supply source, see
    // `both_legs_atomic`/`leg_destination`).
    let primary_superseded_taps = superseded_taps_for(pins);
    let mut superseded_instances = superseded_instances_for(pins, primary_leg.separation_ok);

    let complementary_net_name = complementary.as_ref().map(|comp| comp.net_name.clone());
    let (shared_taps, cap_to_tap_connections) = match complementary {
        // §14.3 MUST: no complementary net resolvable at all -> drop the
        // capacitor from the cluster entirely rather than emit a
        // single-leg suggestion (empty `shared_taps`/`cap_to_tap_
        // connections` — a lone tap with no cap attached is not a useful
        // suggestion). Nothing is superseded either — the primary leg's
        // own existing wiring stays untouched since no replacement is
        // being proposed.
        None => {
            superseded_instances.clear();
            (BTreeMap::new(), Vec::new())
        }
        Some(comp) => {
            superseded_instances.extend(comp.superseded_capacitor.clone());

            if let Some(existing_tap) = &comp.existing_tap {
                build_leg_with_existing_complementary_tap(
                    parent_instance,
                    net_name,
                    &primary_leg,
                    &primary_tap_name,
                    primary_superseded_taps.first().map(String::as_str),
                    &comp,
                    existing_tap,
                    design,
                    laid_out_pins,
                    num_caps,
                )
            } else {
                let (result, extra_superseded) = build_leg_with_synthesized_complementary_tap(
                    parent_instance,
                    net_name,
                    &primary_leg,
                    &primary_tap_name,
                    primary_superseded_taps.first().map(String::as_str),
                    &comp,
                    params,
                    laid_out_pins,
                    design,
                    &with_primary_leg,
                    num_caps,
                );
                superseded_instances.extend(extra_superseded);
                result
            }
        }
    };

    let cap_positions = resolve_cap_positions(
        &cap_to_tap_connections,
        parent_instance,
        suggested_edge,
        ic_center,
        representative,
        params,
        cap_row_sibling_counts,
        num_caps,
    );

    Some(finalize_cluster_suggestion(
        parent_instance,
        net_name,
        decoupling_pins,
        suggested_edge,
        cap_positions,
        shared_taps,
        cap_to_tap_connections,
        complementary_net_name.as_deref(),
        superseded_instances,
    ))
}

/// Assemble the final [`ClusterSuggestion`] once every leg and position has
/// been resolved: dedupes `superseded_instances`, derives the rail-bank
/// geometry and (deprecated) frameless-block wrapper snippet, then fills in
/// the remaining fixed fields (`capacitor_rotation`, `suggested_orientation`).
#[allow(
    clippy::too_many_arguments,
    reason = "one suggestion's full context, no natural sub-struct"
)]
fn finalize_cluster_suggestion(
    parent_instance: &str,
    net_name: &str,
    decoupling_pins: Vec<String>,
    suggested_edge: &str,
    cap_positions: Vec<(i32, i32)>,
    shared_taps: BTreeMap<String, SharedTap>,
    cap_to_tap_connections: Vec<(String, String)>,
    complementary_net_name: Option<&str>,
    superseded_instances: Vec<String>,
) -> ClusterSuggestion {
    let superseded_instances: Vec<String> = {
        let set: std::collections::BTreeSet<String> = superseded_instances.into_iter().collect();
        set.into_iter().collect()
    };

    let rail_bank = build_rail_bank(
        net_name,
        complementary_net_name,
        &cap_positions,
        &cap_to_tap_connections,
    );
    let suggested_wrapper = build_shape_none_wrapper(parent_instance, net_name, &cap_positions, 90);

    ClusterSuggestion {
        parent_instance: parent_instance.to_string(),
        net_name: net_name.to_string(),
        decoupling_pins,
        suggested_edge: suggested_edge.to_string(),
        suggested_orientation: orientation_for(suggested_edge).to_string(),
        cap_positions,
        capacitor_rotation: 90,
        shared_taps,
        cap_to_tap_connections,
        rail_bank,
        superseded_instances,
        suggested_wrapper,
    }
}

/// §14.3 "危険性（MUST）": build `shared_taps` (per-leg, only where
/// separation held) and the synthesized cap's `cap_to_tap_connections`
/// (always BOTH `.p1`/`.p2` legs, falling back per-leg to §14.3(b) explicit
/// wiring wherever that leg's own separation check failed — never a single
/// dangling leg).
///
/// `primary_superseded_tap`/`comp_superseded_tap` are each leg's PRE-
/// EXISTING net tap (if any) — when that leg's separation check FAILED, the
/// fallback wires the cap to that existing tap's `.pin` (§14.3(b): "タップ
/// ⇔IC本体ピンのすべてを明示配線" — the existing tap keeps supplying the IC
/// pin, unchanged; only the capacitor feeding it is replaced), never
/// straight to the IC pin, which would leave a pre-existing tap dangling
/// with no incoming connection once its old capacitor is removed
/// (`superseded_instances`, t53.2 rework round 4 BLOCKER). Only when NO
/// pre-existing tap exists for that leg does the fallback wire straight to
/// the IC pin (the pin already gets its net some other way — see
/// `find_complementary_net`'s Path 2 doc comment).
#[allow(
    clippy::too_many_arguments,
    reason = "one arg pair per leg, no natural sub-struct"
)]
fn both_legs_atomic(
    parent_instance: &str,
    net_name: &str,
    primary_leg: &NetLeg,
    primary_tap_name: &str,
    primary_superseded_tap: Option<&str>,
    comp_leg: &NetLeg,
    comp_tap_name: &str,
    comp_superseded_tap: Option<&str>,
    num_caps: usize,
) -> LegWiring {
    let mut shared_taps = BTreeMap::new();
    for leg in [primary_leg, comp_leg] {
        if leg.separation_ok {
            shared_taps.insert(
                leg.net_name.clone(),
                SharedTap {
                    tap_position: (leg.tap_place.grid_x, leg.tap_place.grid_y),
                    bind_radius: leg.bind_radius,
                },
            );
        }
    }

    let mut cap_to_tap_connections = Vec::with_capacity(num_caps * 2);
    for n in 0..num_caps {
        let cap_name = format!("cluster_cap_{parent_instance}_{net_name}_{n}");
        cap_to_tap_connections.push((
            format!("{cap_name}.p1"),
            leg_destination(primary_leg, primary_tap_name, primary_superseded_tap),
        ));
        cap_to_tap_connections.push((
            format!("{cap_name}.p2"),
            leg_destination(comp_leg, comp_tap_name, comp_superseded_tap),
        ));
    }
    // §14.3(b) "タップ⇔IC本体ピンのすべてを明示配線": when a leg fell back
    // to reusing its pre-existing tap (`leg_destination` above wired the cap
    // to `{existing_tap}.pin`, not the IC pin), that tap's OWN wire to the
    // IC pin must also be (re-)stated — the superseded capacitor that used
    // to carry it is gone, so the tap is otherwise left with no path to the
    // IC pin at all (t53.2 rework round 4 BLOCKER: a `W_NET_TAP_ORPHAN`/
    // `DRC-E002` half-fix that only reconnected the cap, not the tap).
    for (leg, existing_tap) in [
        (primary_leg, primary_superseded_tap),
        (comp_leg, comp_superseded_tap),
    ] {
        if leg.separation_ok {
            continue;
        }
        if let Some(existing_tap) = existing_tap {
            cap_to_tap_connections.push((
                format!("{existing_tap}.pin"),
                format!(
                    "{}.{}",
                    leg.target_pin.instance_name, leg.target_pin.pin_name
                ),
            ));
        }
    }
    (shared_taps, cap_to_tap_connections)
}

/// The wiring destination for one cap leg: the shared tap's `pin` when
/// separation held; otherwise (§14.3(b) fallback) the pre-existing tap this
/// leg supersedes, if any (keeps that tap supplying the IC pin — its own
/// wire to the IC pin is appended separately, see `both_legs_atomic`'s doc
/// comment); otherwise the IC pin itself (no pre-existing tap to preserve,
/// e.g. `find_complementary_net`'s Path 2).
fn leg_destination(leg: &NetLeg, tap_name: &str, superseded_tap: Option<&str>) -> String {
    if leg.separation_ok {
        format!("{tap_name}.pin")
    } else if let Some(existing_tap) = superseded_tap {
        format!("{existing_tap}.pin")
    } else {
        format!(
            "{}.{}",
            leg.target_pin.instance_name, leg.target_pin.pin_name
        )
    }
}

/// `detect_decoupling_clusters` (§14.6) — the primary entry point called
/// from [`super::super::advanced::suggest_placement`]. Combines
/// `aelm parse --json` (electrical types, connection topology) with
/// `aelm layout --json` (`world_position`) to propose `(parent_instance,
/// net_name)` decoupling clusters per §14.1-§14.3.
///
/// Fetches both JSON documents via `--stdin` (matching every other
/// `aelm-mcp` tool's source-streaming convention) and delegates the pure
/// detection logic to [`detect_from_json`].
pub async fn detect_decoupling_clusters(
    cli: &AelmCli,
    source: &str,
    params: ClusterParams,
) -> Result<Vec<ClusterSuggestion>, CliError> {
    let parse_json = cli
        .run_json(&["parse", "--stdin", "--json"], Some(source))
        .await?;
    let parse_json = parse_json.get("data").cloned().unwrap_or(parse_json);
    let layout_json = layout_data(cli, source).await?;

    Ok(detect_from_json(&parse_json, &layout_json, params))
}

/// Pure detection core: given the already-fetched `aelm parse --json`
/// `data` object and `aelm layout --json` `data` object, compute the
/// §14.1-§14.3 cluster suggestions. Split out from
/// [`detect_decoupling_clusters`] so the same logic is reachable from
/// contexts that already have the JSON (e.g. file-path-mode CLI
/// invocations, used by `aelm-mcp/tests/integration.rs`'s pochi-dio
/// `mcu.aelm` E2E test to route around the `--stdin` + `use "..."` import
/// limitation — see that test's doc comment).
///
/// Selects the matching module via [`select_matching_module`] rather than
/// assuming `modules[0]` — multi-module files (e.g. `mcu.aelm`, which has
/// a `Power` module ahead of its real `MCU` top module) would otherwise
/// silently detect zero clusters.
#[must_use]
pub fn detect_from_json(
    parse_json: &Value,
    layout_json: &Value,
    params: ClusterParams,
) -> Vec<ClusterSuggestion> {
    let Some(module) = select_matching_module(parse_json, layout_json) else {
        return Vec::new();
    };
    let design = DesignIndex::from_parse_json(parse_json, module);
    let edges = extract_connection_edges(module);
    let laid_out_pins = extract_laid_out_pins(layout_json);

    let decoupling_pins = find_decoupling_pins(
        &design.instance_types,
        &design.electrical_types,
        &design.net_tap_nets,
        &edges,
    );
    let groups = group_by_cluster_key(&decoupling_pins);

    // §14.3 MUST (both-legs-atomic): a parent IC's `Power` cluster and its
    // `Ground` cluster describe the SAME physical bypass capacitor pair —
    // `build_cluster_suggestion` already merges each cluster with its
    // complementary net's tap via `find_complementary_net`, so processing
    // BOTH clusters independently would emit the same synthesized cap
    // twice (once keyed `VCC_3V3`, once keyed `GND`). Skip a `Ground`-net
    // group whenever a `Power`-net sibling group exists for the same
    // parent — the `Power`-keyed suggestion (matching §14.5's JSON
    // contract convention: `net_name: "VCC_3V3"`, "電源ネットを一次側と
    // する既定の選び方") already covers it via its complementary-net
    // resolution. A `Ground`-only orphan (no `Power` sibling) is still
    // emitted on its own — `find_complementary_net`'s structural fallback
    // may yet resolve ITS complementary net independently.
    // §14.1 "他ピン側"/"設計全体に存在する" (rework round 2 BLOCKER):
    // cluster-tap proposal is iterative, not independent — each accepted
    // suggestion's `shared_taps` are folded into `proposed_taps` before the
    // next suggestion is built, so every later suggestion's separation
    // check competes against every earlier sibling's tap from this SAME
    // run, exactly as it already does against pre-existing file taps.
    let mut suggestions = Vec::with_capacity(groups.len());
    let mut proposed_taps_by_net: BTreeMap<String, Vec<BindTapEntry>> = BTreeMap::new();
    // §14.1 MAJOR (rework round 2): counts, per `(parent_instance,
    // suggested_edge)`, how many cap rows have already been emitted — used
    // to advance each additional same-parent, same-edge cluster's cap row
    // so multiple power nets on one IC never collide at the same position.
    let mut cap_row_sibling_counts: BTreeMap<(String, String), usize> = BTreeMap::new();
    for (key, pins) in &groups {
        let (parent_instance, net_name) = key;
        let is_ground = design
            .net_electrical_types
            .get(net_name)
            .map(String::as_str)
            == Some("Ground");
        if is_ground {
            let has_power_sibling = groups.keys().any(|(p, n)| {
                p == parent_instance
                    && design.net_electrical_types.get(n).map(String::as_str) == Some("Power")
            });
            if has_power_sibling {
                continue;
            }
        }
        if let Some(s) = build_cluster_suggestion(
            key,
            pins,
            &groups,
            &laid_out_pins,
            layout_json,
            &edges,
            params,
            &design,
            &proposed_taps_by_net,
            &cap_row_sibling_counts,
        ) {
            for (leg_net, shared_tap) in &s.shared_taps {
                let tap_name = format!("cluster_tap_{parent_instance}_{leg_net}");
                // A shared complementary-net tap (e.g. `cluster_tap_U1_GND`
                // reused across two power-net clusters on the same parent,
                // see `reuse_or_compute_leg`) must only be accumulated
                // once, not once per sibling that reused it.
                let bucket = proposed_taps_by_net.entry(leg_net.clone()).or_default();
                if !bucket.iter().any(|(name, _, _)| *name == tap_name) {
                    bucket.push((
                        tap_name,
                        GridPoint::new(shared_tap.tap_position.0, shared_tap.tap_position.1),
                        shared_tap.bind_radius,
                    ));
                }
            }
            if !s.cap_positions.is_empty() {
                *cap_row_sibling_counts
                    .entry((parent_instance.clone(), s.suggested_edge.clone()))
                    .or_insert(0) += 1;
            }
            suggestions.push(s);
        }
    }
    suggestions
}
