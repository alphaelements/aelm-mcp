//! §14.5 point 4 decoupling-pin detection heuristic: find power/ground
//! IC pins directly wired to a capacitor, and resolve their net.

use std::collections::BTreeMap;

use super::extract::{ElectricalTypeIndex, LaidOutPin};
use super::separation::{winning_tap_for_pin, BindTapEntry};
use super::suggest::find_pin;

/// §14.5 point 4 "デカップリング対象ピンの判定基準": an instance/pin pair
/// counts as a decoupling target when (1) its `electrical_type` is `Power`
/// or `Ground`, and (2) it is directly wired ("接続先が Capacitor") to a
/// pin belonging to a `Capacitor`-typed instance (part name `"Capacitor"`
/// or symbol template `"capacitor"`, the simple heuristic §14.5 explicitly
/// allows in lieu of stub-library metadata). The candidate's net is then
/// resolved via a net tap wired to that *same* capacitor leg
/// (`V_C1`/`G_C1` pattern, see `find_decoupling_pins`).
fn is_capacitor_part(part_name: &str) -> bool {
    part_name == "Capacitor" || part_name.eq_ignore_ascii_case("capacitor")
}

/// One detected decoupling target: the IC pin plus the net it belongs to
/// (resolved via the *same* capacitor leg the IC pin connects to reaching a
/// net tap), plus the pre-existing instances this pin's manual wiring
/// already uses. A `ClusterSuggestion` built from this pin REPLACES that
/// manual wiring (existing capacitor + its own dedicated net tap) with the
/// shared-tap cluster form — applying the suggestion without removing these
/// is a no-op-at-best, DRC-error-at-worst (the IC pin stays
/// `already_connected` to the old capacitor, starving the new shared tap;
/// §14.3, rework round 3 BLOCKER).
#[derive(Debug, Clone)]
pub(super) struct DecouplingPin {
    pub(super) parent_instance: String,
    pub(super) parent_pin: String,
    pub(super) net_name: String,
    /// The existing `Capacitor` instance directly wired to `parent_pin`
    /// (`cap_leg`'s instance) — superseded by the suggestion's synthesized
    /// `cluster_cap_*` instance.
    pub(super) superseded_capacitor: String,
    /// The existing net tap wired to the *other* leg of
    /// `superseded_capacitor`, if any (superseded by the suggestion's
    /// `shared_taps` entry for this net, when separation holds).
    pub(super) superseded_tap: Option<String>,
}

/// Resolve the net a specific IC pin sits on, independent of whether that
/// pin is a *decoupling* target (i.e. no capacitor need be present): either
/// (a) the pin is wired directly to a net tap, or (b) the pin is wired to a
/// capacitor leg whose *other* leg is wired to a net tap (mirroring
/// `find_decoupling_pins`'s "same leg" resolution, generalized to any
/// pin/net, not just power/ground).
///
/// Returns `(net_name, direct_tap)`: `direct_tap` is `Some` only for case
/// (a) — the pin's EXISTING tap instance, which the caller must reuse
/// as-is (never propose a second, differently-named tap for a pin that
/// already has a direct one — the old tap would otherwise be left dangling
/// with no incoming wire once nothing supersedes it, since it is never
/// listed as superseded either; t53.2 rework round 4 BLOCKER). Case (b)
/// returns `None` for `direct_tap`: the pin's OWN wiring is to a capacitor,
/// not a tap, so a new synthesized tap is a genuine addition, not a
/// replacement.
///
/// Used by `suggest::find_complementary_net` (§14.3 "危険性 MUST") to find
/// a cluster's *complementary* net — e.g. an IC's `GND` pin's net, when
/// building the `VCC_3V3` cluster suggestion, so a synthesized bypass
/// capacitor's second leg always has a real destination net (never a
/// dangling passive leg left to `bind`'s candidate pool).
pub(super) fn resolve_pin_net(
    instance_name: &str,
    pin_name: &str,
    instance_types: &BTreeMap<String, String>,
    net_tap_nets: &BTreeMap<String, String>,
    edges: &[((String, String), (String, String))],
) -> Option<(String, Option<String>)> {
    let mut adjacency: BTreeMap<(String, String), Vec<(String, String)>> = BTreeMap::new();
    for (a, b) in edges {
        adjacency.entry(a.clone()).or_default().push(b.clone());
        adjacency.entry(b.clone()).or_default().push(a.clone());
    }
    let key = (instance_name.to_string(), pin_name.to_string());
    let neighbours = adjacency.get(&key)?;

    // (a) direct tap neighbour.
    if let Some((tap_inst, net)) = neighbours.iter().find_map(|(inst, _)| {
        net_tap_nets
            .get(inst)
            .map(|net| (inst.clone(), net.clone()))
    }) {
        return Some((net, Some(tap_inst)));
    }

    // (b) via a capacitor's *other* leg reaching a tap (mirrors
    // `find_decoupling_pins`'s `net_for_leg`): any pin on that same
    // capacitor instance other than the leg wired to `pin_name`.
    for (cap_inst, cap_pin) in neighbours {
        let is_capacitor = instance_types
            .get(cap_inst)
            .is_some_and(|ty| is_capacitor_part(ty));
        if !is_capacitor {
            continue;
        }
        let other_legs = adjacency
            .keys()
            .filter(|(inst, pin)| inst == cap_inst && pin != cap_pin);
        for other_leg in other_legs {
            let Some(leg_neighbours) = adjacency.get(other_leg) else {
                continue;
            };
            if let Some(net) = leg_neighbours
                .iter()
                .find_map(|(inst, _)| net_tap_nets.get(inst).cloned())
            {
                return Some((net, None));
            }
        }
    }
    None
}

/// Resolve a pin's net via an existing `bind` tap's radius, when the pin has
/// no explicit `connections{}` edge at all — i.e. its net comes purely from
/// `net_tap_synth::resolve_auto_bindings`' implicit radius-based matching
/// (BD-Layout §14, `net_tap_synth.rs`), never a wire `resolve_pin_net`'s
/// edge-adjacency walk can see.
///
/// t73.5's rail-bank migration turned `mcu.aelm`'s `U1.gnd_1`-`gnd_4` from
/// explicitly-wired pins (the OLD `find_complementary_net` Path 2 comment's
/// "`U1.gnd_N` wired straight to a tap" case) into auto-bind-only pins: no
/// `connections{}` entry names them at all, so `edges` never contains them
/// and `resolve_pin_net` alone always returns `None` for the whole rail bank
/// — `find_complementary_net`'s GND leg then silently disappears (empty
/// `shared_taps`) even though `V_IOVDD`(radius 48)/`G_IOVDD`(radius 33) DO
/// resolve every one of those pins at `aelm check` time (confirmed via
/// `aelm check --json`'s `I_BIND_001` diagnostics against the real file).
///
/// Uses the same nearest-tap-wins matching `check_cluster_separation`'s
/// `winning_tap_for_pin` already implements (§14.1 branch (a)/(d)), so this
/// mirrors the production auto-bind winner exactly rather than a
/// re-invented approximation.
pub(super) fn resolve_pin_net_via_bind(
    instance_name: &str,
    pin_name: &str,
    net_name: &str,
    existing_bind_taps: &BTreeMap<String, (String, f64)>,
    laid_out_pins: &[LaidOutPin],
) -> Option<String> {
    let target_pin = find_pin(laid_out_pins, instance_name, pin_name)?;
    let same_net_taps: Vec<BindTapEntry> = existing_bind_taps
        .iter()
        .filter(|(_, (net, _))| net == net_name)
        .filter_map(|(tap_name, (_, radius))| {
            let tap_pin = find_pin(laid_out_pins, tap_name, "pin")?;
            Some((tap_name.clone(), tap_pin.world_position, *radius))
        })
        .collect();
    winning_tap_for_pin(target_pin.world_position, &same_net_taps)
}

/// Find every `(parent_instance, parent_pin)` that is a power/ground pin
/// directly wired to a capacitor pin (§14.5 point 4: "接続先が Capacitor" —
/// mirrors `mcu.aelm`'s existing `C1.p1 -> U1.iovdd_1` pattern), and resolve
/// the net name via a net tap wired to that *same* capacitor leg
/// (`V_C1.pin -> C1.p1`, `C1.p1 -> U1.iovdd_1` — both edges touch `C1.p1`).
///
/// Deliberately does **not** resolve the net from an arbitrary leg of the
/// capacitor: a single bypass capacitor commonly bridges two different nets
/// (e.g. `p1` on `VCC_3V3`, `p2` on `GND`, mirrored by
/// `aelm-mcp/tests/fixtures/decoupling_cluster.aelm`'s `C1`), so resolving
/// via "any leg" can silently attribute the wrong net to the IC pin.
pub(super) fn find_decoupling_pins(
    instance_types: &BTreeMap<String, String>,
    electrical_types: &ElectricalTypeIndex,
    net_tap_nets: &BTreeMap<String, String>,
    edges: &[((String, String), (String, String))],
) -> Vec<DecouplingPin> {
    // Adjacency: (instance, pin) -> Vec<(instance, pin)>, both directions.
    let mut adjacency: BTreeMap<(String, String), Vec<(String, String)>> = BTreeMap::new();
    for (a, b) in edges {
        adjacency.entry(a.clone()).or_default().push(b.clone());
        adjacency.entry(b.clone()).or_default().push(a.clone());
    }

    // Resolve the net (and the tap instance carrying it) a specific
    // capacitor *leg* sits on: a net tap directly wired to that exact
    // (instance, pin), not any other leg of the same capacitor instance.
    let tap_for_leg = |leg: &(String, String)| -> Option<(String, String)> {
        adjacency
            .get(leg)
            .into_iter()
            .flatten()
            .find_map(|(inst, _)| {
                net_tap_nets
                    .get(inst)
                    .cloned()
                    .map(|net| (inst.clone(), net))
            })
    };

    let mut found = Vec::new();
    for (instance_name, part_name) in instance_types {
        if is_capacitor_part(part_name) || net_tap_nets.contains_key(instance_name) {
            continue; // taps and capacitors themselves are never the "parent IC".
        }
        for ((pn, p_pin), elec) in electrical_types
            .iter()
            .filter(|((pn, _), _)| pn == part_name)
        {
            let _ = pn;
            if elec != "Power" && elec != "Ground" {
                continue;
            }
            let key = (instance_name.clone(), p_pin.clone());
            let Some(neighbours) = adjacency.get(&key) else {
                continue;
            };
            // Direct capacitor neighbour (§14.5 point 4: "接続先が
            // Capacitor" — connection destination is a Capacitor instance).
            let Some(cap_leg) = neighbours.iter().find(|(inst, _)| {
                instance_types
                    .get(inst)
                    .is_some_and(|ty| is_capacitor_part(ty))
            }) else {
                continue;
            };
            // `cap_leg` itself (e.g. `CG1.p1`) is the 3-way junction: the
            // same (instance, pin) key is wired to both the IC pin and,
            // typically, a net tap (`G_CG1.pin -> CG1.p1`, `CG1.p1 ->
            // U1.gnd` — both edges touch `CG1.p1`).
            let Some((superseded_tap, net_name)) = tap_for_leg(cap_leg) else {
                continue; // this specific leg does not reach a net tap.
            };
            found.push(DecouplingPin {
                parent_instance: instance_name.clone(),
                parent_pin: p_pin.clone(),
                net_name,
                superseded_capacitor: cap_leg.0.clone(),
                superseded_tap: Some(superseded_tap),
            });
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::super::types::GridPoint;
    use super::*;

    // ── find_decoupling_pins ─────────────────────────────────────────────

    /// `(instance_types, electrical_types, net_tap_nets, connection_edges)`
    /// — the four lookup tables `find_decoupling_pins` consumes, bundled
    /// into a named alias purely to keep test-fixture signatures readable.
    type Fixture = (
        BTreeMap<String, String>,
        ElectricalTypeIndex,
        BTreeMap<String, String>,
        Vec<((String, String), (String, String))>,
    );

    fn u1_vcc_gnd_cluster_fixture() -> Fixture {
        // Mirrors `mcu.aelm`'s existing manual pattern (§14 background,
        // e.g. `C1`/`V_C1`/`G_C1`): the IC pin and a net tap are *both*
        // wired to the *same* capacitor leg (`V_C1.pin -> C1.p1`,
        // `C1.p1 -> U1.iovdd_1`), with the capacitor's other leg going to a
        // different net's tap. `detect_decoupling_clusters` looks for
        // exactly this shape (§14.5 point 4: "接続先が Capacitor" —
        // connection destination is a Capacitor) to find candidates worth
        // collapsing into a §14.3(a) shared-tap cluster.
        let mut instance_types = BTreeMap::new();
        instance_types.insert("U1".to_string(), "MiniIc".to_string());
        instance_types.insert("CU1_1".to_string(), "Capacitor".to_string());
        instance_types.insert("CU1_2".to_string(), "Capacitor".to_string());
        instance_types.insert("CU1_3".to_string(), "Capacitor".to_string());

        let mut electrical_types = BTreeMap::new();
        electrical_types.insert(
            ("MiniIc".to_string(), "vcc".to_string()),
            "Power".to_string(),
        );
        electrical_types.insert(
            ("MiniIc".to_string(), "gnd".to_string()),
            "Ground".to_string(),
        );
        electrical_types.insert(
            ("Capacitor".to_string(), "p1".to_string()),
            "Passive".to_string(),
        );
        electrical_types.insert(
            ("Capacitor".to_string(), "p2".to_string()),
            "Passive".to_string(),
        );

        let mut net_tap_nets = BTreeMap::new();
        net_tap_nets.insert("VU1".to_string(), "VCC_3V3".to_string());
        net_tap_nets.insert("GU1".to_string(), "GND".to_string());

        // CU1_1/CU1_2 decouple U1.vcc (their p1 -> U1.vcc AND p1 -> VU1.pin,
        // same leg); CU1_3 decouples U1.gnd (p1 -> U1.gnd AND p1 -> GU1.pin)
        // — matching `mcu.aelm`'s `V_C1.pin -> C1.p1` / `C1.p1 ->
        // U1.iovdd_1` shape. The unused `p2` leg of each capacitor is left
        // dangling here (irrelevant to this fixture).
        let edges = vec![
            (
                ("CU1_1".to_string(), "p1".to_string()),
                ("U1".to_string(), "vcc".to_string()),
            ),
            (
                ("CU1_1".to_string(), "p1".to_string()),
                ("VU1".to_string(), "pin".to_string()),
            ),
            (
                ("CU1_2".to_string(), "p1".to_string()),
                ("U1".to_string(), "vcc".to_string()),
            ),
            (
                ("CU1_2".to_string(), "p1".to_string()),
                ("VU1".to_string(), "pin".to_string()),
            ),
            (
                ("CU1_3".to_string(), "p1".to_string()),
                ("U1".to_string(), "gnd".to_string()),
            ),
            (
                ("CU1_3".to_string(), "p1".to_string()),
                ("GU1".to_string(), "pin".to_string()),
            ),
        ];
        (instance_types, electrical_types, net_tap_nets, edges)
    }

    #[test]
    fn test_find_decoupling_pins_detects_power_and_ground_via_tap_hop() {
        let (instance_types, electrical_types, net_tap_nets, edges) = u1_vcc_gnd_cluster_fixture();
        let found = find_decoupling_pins(&instance_types, &electrical_types, &net_tap_nets, &edges);
        assert_eq!(found.len(), 2);
        let vcc = found
            .iter()
            .find(|d| d.parent_pin == "vcc")
            .expect("vcc pin should be detected");
        assert_eq!(vcc.parent_instance, "U1");
        assert_eq!(vcc.net_name, "VCC_3V3");
        let gnd = found
            .iter()
            .find(|d| d.parent_pin == "gnd")
            .expect("gnd pin should be detected");
        assert_eq!(gnd.parent_instance, "U1");
        assert_eq!(gnd.net_name, "GND");
    }

    #[test]
    fn test_find_decoupling_pins_resolves_net_via_the_specific_leg_not_any_leg() {
        // Regression test: a single capacitor bridging two different nets
        // (`aelm-mcp/tests/fixtures/decoupling_cluster.aelm`'s `C1`: p1 ->
        // both U1.vcc and a VCC_3V3 tap, p2 -> a GND tap). The net for
        // `U1.vcc` MUST be resolved via `C1.p1` (the leg actually shared
        // with `U1.vcc`), not via `C1.p2` (a different leg on a different
        // net) — resolving "any leg of the capacitor" would wrongly report
        // `U1.vcc`'s net as GND.
        let mut instance_types = BTreeMap::new();
        instance_types.insert("U1".to_string(), "MiniIc".to_string());
        instance_types.insert("C1".to_string(), "Capacitor".to_string());

        let mut electrical_types = BTreeMap::new();
        electrical_types.insert(
            ("MiniIc".to_string(), "vcc".to_string()),
            "Power".to_string(),
        );
        electrical_types.insert(
            ("Capacitor".to_string(), "p1".to_string()),
            "Passive".to_string(),
        );
        electrical_types.insert(
            ("Capacitor".to_string(), "p2".to_string()),
            "Passive".to_string(),
        );

        let mut net_tap_nets = BTreeMap::new();
        net_tap_nets.insert("V_C1".to_string(), "VCC_3V3".to_string());
        net_tap_nets.insert("G_C1".to_string(), "GND".to_string());

        // U1.vcc shares leg `p2` (not `p1`) with the VCC_3V3 tap, and `p1`
        // (alphabetically first) goes to the GND tap instead — a naive
        // "any leg of the capacitor reaches a tap" resolver iterating pins
        // in name order would pick `p1`'s net (GND) first and get this
        // wrong.
        let edges = vec![
            (
                ("V_C1".to_string(), "pin".to_string()),
                ("C1".to_string(), "p2".to_string()),
            ),
            (
                ("C1".to_string(), "p2".to_string()),
                ("U1".to_string(), "vcc".to_string()),
            ),
            (
                ("C1".to_string(), "p1".to_string()),
                ("G_C1".to_string(), "pin".to_string()),
            ),
        ];

        let found = find_decoupling_pins(&instance_types, &electrical_types, &net_tap_nets, &edges);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].parent_instance, "U1");
        assert_eq!(found[0].parent_pin, "vcc");
        assert_eq!(
            found[0].net_name, "VCC_3V3",
            "must resolve via C1.p2 (shared with U1.vcc), not C1.p1 (a different net)"
        );
    }

    #[test]
    fn test_find_decoupling_pins_different_parent_ics_are_distinct() {
        // §14.1 clustering-unit requirement: same net, different parent ICs
        // must not collapse into one detected pin set (this is enforced by
        // returning per-instance entries; grouping into clusters happens
        // downstream in `detect_decoupling_clusters`).
        let (mut instance_types, mut electrical_types, mut net_tap_nets, mut edges) =
            u1_vcc_gnd_cluster_fixture();
        instance_types.insert("U2".to_string(), "MiniIc".to_string());
        instance_types.insert("CU2_1".to_string(), "Capacitor".to_string());
        net_tap_nets.insert("VU2".to_string(), "VCC_3V3".to_string());
        electrical_types.insert(
            ("MiniIc".to_string(), "vcc".to_string()),
            "Power".to_string(),
        );
        edges.push((
            ("CU2_1".to_string(), "p1".to_string()),
            ("U2".to_string(), "vcc".to_string()),
        ));
        edges.push((
            ("CU2_1".to_string(), "p1".to_string()),
            ("VU2".to_string(), "pin".to_string()),
        ));

        let found = find_decoupling_pins(&instance_types, &electrical_types, &net_tap_nets, &edges);
        let u1_vcc = found
            .iter()
            .find(|d| d.parent_instance == "U1" && d.parent_pin == "vcc")
            .expect("U1.vcc detected");
        let u2_vcc = found
            .iter()
            .find(|d| d.parent_instance == "U2" && d.parent_pin == "vcc")
            .expect("U2.vcc detected");
        assert_eq!(u1_vcc.net_name, "VCC_3V3");
        assert_eq!(u2_vcc.net_name, "VCC_3V3");
        assert_ne!(u1_vcc.parent_instance, u2_vcc.parent_instance);
    }

    #[test]
    fn test_find_decoupling_pins_ignores_pins_not_wired_to_capacitor() {
        // A power pin wired straight to a tap with no capacitor anywhere on
        // that tap must not be reported (mirrors mcu.aelm's `V_C4` cross-net
        // exclusion pattern — not every power pin near a tap is a
        // decoupling target).
        let mut instance_types = BTreeMap::new();
        instance_types.insert("U1".to_string(), "MiniIc".to_string());
        let mut electrical_types = BTreeMap::new();
        electrical_types.insert(
            ("MiniIc".to_string(), "vcc".to_string()),
            "Power".to_string(),
        );
        let mut net_tap_nets = BTreeMap::new();
        net_tap_nets.insert("V1".to_string(), "VCC_3V3".to_string());
        let edges = vec![(
            ("U1".to_string(), "vcc".to_string()),
            ("V1".to_string(), "pin".to_string()),
        )];

        let found = find_decoupling_pins(&instance_types, &electrical_types, &net_tap_nets, &edges);
        assert!(found.is_empty());
    }

    #[test]
    fn test_find_decoupling_pins_skips_capacitor_and_tap_instances_as_parent() {
        // Capacitor pins are themselves Passive (not Power/Ground), so they
        // are naturally excluded by the electrical_type filter — this test
        // documents that guarantee explicitly.
        let (instance_types, electrical_types, net_tap_nets, edges) = u1_vcc_gnd_cluster_fixture();
        let found = find_decoupling_pins(&instance_types, &electrical_types, &net_tap_nets, &edges);
        assert!(found.iter().all(|d| d.parent_instance == "U1"));
    }

    // ── resolve_pin_net ──────────────────────────────────────────────────

    #[test]
    fn test_resolve_pin_net_direct_tap_wire() {
        // `U1.gnd -> G_MCU.pin` (mirrors mcu.aelm's U1.gnd_N pattern): no
        // capacitor in between, just a direct wire to a net tap.
        let instance_types = BTreeMap::new();
        let mut net_tap_nets = BTreeMap::new();
        net_tap_nets.insert("G_MCU".to_string(), "GND".to_string());
        let edges = vec![(
            ("U1".to_string(), "gnd".to_string()),
            ("G_MCU".to_string(), "pin".to_string()),
        )];
        let net = resolve_pin_net("U1", "gnd", &instance_types, &net_tap_nets, &edges);
        assert_eq!(
            net,
            Some(("GND".to_string(), Some("G_MCU".to_string()))),
            "direct-tap case must return the existing tap's instance name"
        );
    }

    #[test]
    fn test_resolve_pin_net_via_capacitor_other_leg() {
        // `U1.vcc -> C1.p1`, `C1.p2 -> G_C1.pin`: the pin's own net is
        // resolved via the capacitor's *other* leg reaching a tap.
        let mut instance_types = BTreeMap::new();
        instance_types.insert("C1".to_string(), "Capacitor".to_string());
        let mut net_tap_nets = BTreeMap::new();
        net_tap_nets.insert("G_C1".to_string(), "GND".to_string());
        let edges = vec![
            (
                ("U1".to_string(), "vcc".to_string()),
                ("C1".to_string(), "p1".to_string()),
            ),
            (
                ("C1".to_string(), "p2".to_string()),
                ("G_C1".to_string(), "pin".to_string()),
            ),
        ];
        let net = resolve_pin_net("U1", "vcc", &instance_types, &net_tap_nets, &edges);
        assert_eq!(
            net,
            Some(("GND".to_string(), None)),
            "capacitor-hop case must return None for existing_tap — the pin's \
             own wiring is to a capacitor, not a tap, so no reuse is possible"
        );
    }

    #[test]
    fn test_resolve_pin_net_unresolvable_returns_none() {
        let instance_types = BTreeMap::new();
        let net_tap_nets = BTreeMap::new();
        let edges = vec![];
        let net = resolve_pin_net("U1", "vcc", &instance_types, &net_tap_nets, &edges);
        assert_eq!(net, None);
    }

    // ── resolve_pin_net_via_bind ─────────────────────────────────────────

    fn laid_out_pin(instance_name: &str, pin_name: &str, x: i32, y: i32) -> LaidOutPin {
        LaidOutPin {
            instance_name: instance_name.to_string(),
            part_name: String::new(),
            pin_name: pin_name.to_string(),
            world_position: GridPoint::new(x, y),
            direction: "Left".to_string(),
        }
    }

    #[test]
    fn test_resolve_pin_net_via_bind_finds_pin_with_no_explicit_edge() {
        // Mirrors mcu.aelm post-t73.5: U1.gnd_1 has NO connections{} edge at
        // all (net_tap_synth's auto-bind resolves it purely by radius), so
        // `resolve_pin_net` alone always returns None for it — this is the
        // fallback that must still find its net via the existing bind tap's
        // radius, exactly like `aelm check`'s real auto-bind resolution.
        let mut existing_bind_taps = BTreeMap::new();
        existing_bind_taps.insert("G_IOVDD".to_string(), ("GND".to_string(), 33.0));
        let laid_out_pins = vec![
            laid_out_pin("G_IOVDD", "pin", 36, 62),
            laid_out_pin("U1", "gnd_1", 56, 49),
        ];
        let net =
            resolve_pin_net_via_bind("U1", "gnd_1", "GND", &existing_bind_taps, &laid_out_pins);
        assert_eq!(
            net,
            Some("G_IOVDD".to_string()),
            "U1.gnd_1 must resolve to G_IOVDD via radius match even with zero explicit edges"
        );
    }

    #[test]
    fn test_resolve_pin_net_via_bind_out_of_radius_returns_none() {
        let mut existing_bind_taps = BTreeMap::new();
        existing_bind_taps.insert("G_FAR".to_string(), ("GND".to_string(), 5.0));
        let laid_out_pins = vec![
            laid_out_pin("G_FAR", "pin", 0, 0),
            laid_out_pin("U1", "gnd_1", 100, 100),
        ];
        let net =
            resolve_pin_net_via_bind("U1", "gnd_1", "GND", &existing_bind_taps, &laid_out_pins);
        assert_eq!(
            net, None,
            "a pin outside every same-net bind tap's radius must resolve to None"
        );
    }

    #[test]
    fn test_resolve_pin_net_via_bind_ignores_other_net_taps() {
        // A same-position bind tap on a DIFFERENT net must never win —
        // `resolve_pin_net_via_bind` is only ever called with the candidate
        // net already fixed by the caller (mirrors `check_cluster_
        // separation`'s single-net restriction).
        let mut existing_bind_taps = BTreeMap::new();
        existing_bind_taps.insert("V_OTHER".to_string(), ("VCC_3V3".to_string(), 33.0));
        let laid_out_pins = vec![
            laid_out_pin("V_OTHER", "pin", 36, 62),
            laid_out_pin("U1", "gnd_1", 36, 62),
        ];
        let net =
            resolve_pin_net_via_bind("U1", "gnd_1", "GND", &existing_bind_taps, &laid_out_pins);
        assert_eq!(net, None);
    }

    #[test]
    fn test_resolve_pin_net_via_bind_unknown_pin_returns_none() {
        let existing_bind_taps = BTreeMap::new();
        let laid_out_pins = vec![];
        let net =
            resolve_pin_net_via_bind("U1", "gnd_1", "GND", &existing_bind_taps, &laid_out_pins);
        assert_eq!(net, None);
    }
}
