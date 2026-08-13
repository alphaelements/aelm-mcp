//! `DesignIndex`: the bundle of `parse --json`-derived lookup tables used
//! by `suggest::build_cluster_suggestion`, plus the §14.1 "事前チェック"
//! input builder (`build_separation_inputs`) that reads it.

use std::collections::BTreeMap;

use serde_json::Value;

use super::extract::{
    extract_already_connected_pins, extract_electrical_types, extract_existing_bind_taps,
    extract_instance_types, extract_net_electrical_types, extract_net_tap_nets, LaidOutPin,
};
use super::separation::{BindTapEntry, CompatiblePinEntry};
use super::suggest::find_pin;
use super::types::PinRef;

/// Bundle of `parse --json`-derived lookup tables shared by
/// `build_separation_inputs`/`build_cluster_suggestion`, so neither needs a
/// long flat parameter list for what is really "the parsed design".
pub(super) struct DesignIndex {
    pub(super) instance_types: BTreeMap<String, String>,
    pub(super) electrical_types: BTreeMap<(String, String), String>,
    pub(super) net_tap_nets: BTreeMap<String, String>,
    pub(super) net_electrical_types: BTreeMap<String, String>,
    pub(super) existing_bind_taps: BTreeMap<String, (String, f64)>,
    already_connected: std::collections::BTreeSet<(String, String)>,
}

impl DesignIndex {
    /// `parse_json` is the full `aelm parse --json` `data` object
    /// (`parts[]` + `modules[]`); `module` is the single module selected
    /// via [`select_matching_module`] (matched against `layout_json`, so
    /// multi-module files like `circuits/pochi-dio/mcu.aelm` resolve
    /// against the same module `layout --json` used, not just
    /// `modules[0]`).
    pub(super) fn from_parse_json(parse_json: &Value, module: &Value) -> Self {
        Self {
            instance_types: extract_instance_types(module),
            electrical_types: extract_electrical_types(parse_json),
            net_tap_nets: extract_net_tap_nets(module),
            net_electrical_types: extract_net_electrical_types(module),
            existing_bind_taps: extract_existing_bind_taps(module),
            already_connected: extract_already_connected_pins(module),
        }
    }

    /// Look up an existing `bind` tap's real pin geometry (position and
    /// radius) from `layout --json`. Used when a complementary leg reuses a
    /// pre-existing direct tap verbatim
    /// (`suggest::ComplementaryNet::existing_tap`) rather than proposing a
    /// new synthesized one.
    pub(super) fn existing_bind_tap_geometry(
        &self,
        tap_name: &str,
        laid_out_pins: &[LaidOutPin],
    ) -> Option<(super::types::GridPoint, f64)> {
        let (_, radius) = self.existing_bind_taps.get(tap_name)?;
        let pin = find_pin(laid_out_pins, tap_name, "pin")?;
        Some((pin.world_position, *radius))
    }
}

/// Build the `all_bind_taps` / `all_compatible_pins` inputs
/// `check_cluster_separation` needs (§14.1 "事前チェック"), scoped to the
/// single net `net_name` this candidate tap would bind: existing `bind`
/// taps already on that net, PLUS every sibling cluster tap already
/// accepted earlier in this same `detect_from_json` run
/// (`proposed_taps` — §14.1 "他ピン側" is defined over 設計全体に存在する
/// taps, and the separation guarantee is enforced at 提案生成時, not
/// deferred to DRC time; a tap this same run is about to propose is just as
/// real a competitor as one already sitting in the parsed file — rework
/// round 2 BLOCKER), and every other same-net, type-compatible,
/// not-already-connected, non-tap pin belonging to a *different* parent
/// instance (§14.1 branch (f) — net-tap synthetic pins are excluded by
/// construction, since `laid_out_pins` candidates are filtered against
/// `net_tap_nets` below, before any other exclusion is applied).
pub(super) fn build_separation_inputs(
    net_name: &str,
    parent_instance: &str,
    laid_out_pins: &[LaidOutPin],
    design: &DesignIndex,
    proposed_taps: &[BindTapEntry],
) -> (Vec<BindTapEntry>, Vec<CompatiblePinEntry>) {
    let mut all_bind_taps: Vec<BindTapEntry> = design
        .existing_bind_taps
        .iter()
        .filter(|(_, (net, _))| net == net_name)
        .filter_map(|(tap_name, (_, radius))| {
            let pin = find_pin(laid_out_pins, tap_name, "pin")?;
            Some((tap_name.clone(), pin.world_position, *radius))
        })
        .collect();
    let existing_names: std::collections::BTreeSet<String> = all_bind_taps
        .iter()
        .map(|(name, _, _)| name.clone())
        .collect();
    // A sibling tap already accumulated earlier in this same run.
    // `net_name` scoping happens by construction — callers only push a
    // leg's own net's tap into `proposed_taps` for that net (see
    // `suggest::detect_from_json`'s accumulation), so no further net filter
    // is needed here beyond de-duplicating against `all_bind_taps` (an
    // existing file tap sharing a name with a proposed one should not
    // appear twice).
    all_bind_taps.extend(
        proposed_taps
            .iter()
            .filter(|(tap_name, _, _)| !existing_names.contains(tap_name))
            .cloned(),
    );

    let net_elec = design.net_electrical_types.get(net_name);
    let all_compatible_pins: Vec<CompatiblePinEntry> = laid_out_pins
        .iter()
        .filter(|p| p.instance_name != parent_instance)
        // Branch (f): exclude any net tap's own synthetic pin.
        .filter(|p| !design.net_tap_nets.contains_key(&p.instance_name))
        // Branch (b): exclude already-connected pins.
        .filter(|p| {
            !design
                .already_connected
                .contains(&(p.instance_name.clone(), p.pin_name.clone()))
        })
        .filter(|p| {
            let Some(inst_type) = design.instance_types.get(&p.instance_name) else {
                return false;
            };
            let Some(pin_elec) = design
                .electrical_types
                .get(&(inst_type.clone(), p.pin_name.clone()))
            else {
                return false;
            };
            electrical_types_compatible(net_elec.map(String::as_str), pin_elec)
        })
        .map(|p| {
            (
                PinRef {
                    instance_name: p.instance_name.clone(),
                    pin_name: p.pin_name.clone(),
                },
                p.world_position,
            )
        })
        .collect();

    (all_bind_taps, all_compatible_pins)
}

/// §14.1 branch (e) / `net_tap_synth.rs:617-628`'s `distinct_nets.len() > 1`
/// check: a pin whose candidate tap set spans MORE THAN ONE net gets
/// `E_BIND_001` (ambiguous) and is left UNCONNECTED — `check_cluster_
/// separation`'s "対象ピン側"/"他ピン側" predicate is deliberately scoped to
/// a single net (`build_separation_inputs` only ever builds same-net
/// `all_bind_taps`), so it cannot see this case at all: two same-parent
/// clusters on DIFFERENT nets (e.g. `VCC_3V3` and `DVDD_CORE`, both
/// `Passive`-compatible with a shared bypass cap's leg) can each report
/// `separation_ok = true` independently while their tap radii both reach a
/// THIRD pin that ends up ambiguous (t53.2 rework round 4 BLOCKER).
///
/// Returns `true` iff `target_pin_pos` has candidates spanning more than
/// one net among `all_taps_by_net` (every `bind` tap in the design PLUS
/// every tap this same `detect_from_json` run has proposed so far, keyed by
/// net — the caller passes ALL nets, not just this leg's own).
#[must_use]
pub(super) fn pin_has_cross_net_ambiguity(
    target_pin_pos: super::types::GridPoint,
    all_taps_by_net: &BTreeMap<String, Vec<BindTapEntry>>,
) -> bool {
    let mut distinct_nets: std::collections::BTreeSet<&str> = std::collections::BTreeSet::new();
    for (net_name, taps) in all_taps_by_net {
        let reaches = taps.iter().any(|(_, tap_pos, radius)| {
            let dx = (tap_pos.grid_x - target_pin_pos.grid_x).unsigned_abs();
            let dy = (tap_pos.grid_y - target_pin_pos.grid_y).unsigned_abs();
            f64::from(dx + dy) <= *radius
        });
        if reaches {
            distinct_nets.insert(net_name.as_str());
        }
    }
    distinct_nets.len() > 1
}

/// Every net's `bind` taps (existing file taps PLUS proposed taps from this
/// same `detect_from_json` run), keyed by net name — the input
/// [`pin_has_cross_net_ambiguity`] needs to see across ALL nets at once,
/// unlike [`build_separation_inputs`] which is deliberately scoped to one.
#[must_use]
pub(super) fn all_taps_by_net(
    laid_out_pins: &[LaidOutPin],
    design: &DesignIndex,
    all_proposed_taps_by_net: &BTreeMap<String, Vec<BindTapEntry>>,
) -> BTreeMap<String, Vec<BindTapEntry>> {
    let mut by_net: BTreeMap<String, Vec<BindTapEntry>> = BTreeMap::new();
    for (tap_name, (net_name, radius)) in &design.existing_bind_taps {
        if let Some(pin) = find_pin(laid_out_pins, tap_name, "pin") {
            by_net.entry(net_name.clone()).or_default().push((
                tap_name.clone(),
                pin.world_position,
                *radius,
            ));
        }
    }
    for (net_name, taps) in all_proposed_taps_by_net {
        let existing_names: std::collections::BTreeSet<String> = by_net
            .get(net_name)
            .into_iter()
            .flatten()
            .map(|(name, _, _)| name.clone())
            .collect();
        let fresh: Vec<BindTapEntry> = taps
            .iter()
            .filter(|(name, _, _)| !existing_names.contains(name))
            .cloned()
            .collect();
        by_net.entry(net_name.clone()).or_default().extend(fresh);
    }
    by_net
}

/// Mirrors `net_tap_synth.rs::electrical_types_compatible`: a net with no
/// declared electrical type accepts any pin; otherwise `Passive` pins are
/// compatible with any net, and non-`Passive` pins must match exactly.
fn electrical_types_compatible(net_elec: Option<&str>, pin_elec: &str) -> bool {
    match net_elec {
        None => true,
        Some(net_elec) => pin_elec == "Passive" || pin_elec == net_elec,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_electrical_types_compatible_passive_matches_any_net() {
        assert!(electrical_types_compatible(Some("Power"), "Passive"));
        assert!(electrical_types_compatible(Some("Ground"), "Passive"));
    }

    #[test]
    fn test_electrical_types_compatible_exact_match_required_for_non_passive() {
        assert!(electrical_types_compatible(Some("Power"), "Power"));
        assert!(!electrical_types_compatible(Some("Power"), "Ground"));
    }

    #[test]
    fn test_electrical_types_compatible_no_net_type_accepts_all() {
        assert!(electrical_types_compatible(None, "Power"));
    }

    #[test]
    fn test_electrical_types_compatible_mismatched_types_rejected() {
        assert!(!electrical_types_compatible(Some("Ground"), "Power"));
    }

    // ── build_separation_inputs: branch (f) net-tap-synthetic-pin exclusion ──
    //
    // Regression test for the round-4 spec's named highest-risk regression
    // (handoff note: "分岐(f)を...他の候補構築ロジックより先に適用しないと
    // ...実装側で再発する" — the t53.0 round-1 BLOCKER precedent). Two ICs
    // share a net and each has its own nearby `bind` tap; branch (f) must
    // exclude every tap's own synthetic `pin` from `all_compatible_pins`,
    // otherwise adjacent taps would see each other's synthetic pin as a
    // spurious "other-parent compatible pin" and reject each other's
    // separation check even when the real ICs are correctly separated.

    fn gnd_pin(instance_name: &str, x: i32, y: i32) -> LaidOutPin {
        LaidOutPin {
            instance_name: instance_name.to_string(),
            part_name: "MiniIc".to_string(),
            pin_name: "gnd".to_string(),
            world_position: super::super::types::GridPoint::new(x, y),
            direction: "Right".to_string(),
        }
    }

    fn tap_pin(instance_name: &str, x: i32, y: i32) -> LaidOutPin {
        // Real net taps DO appear in `module.instances[]` with a real
        // symbol part (`gnd_flag`, `power_flag`, ...) and therefore DO get
        // an `instance_types` entry in production — unlike a naive fixture
        // that omits it, which would let branch (g)'s defensive `None`
        // check accidentally mask a missing branch (f) (see the companion
        // test below). `GndFlag`'s `pin` is `Passive`-typed, matching
        // `power_flag`/`gnd_flag`'s real stub definitions.
        LaidOutPin {
            instance_name: instance_name.to_string(),
            part_name: "GndFlag".to_string(),
            pin_name: "pin".to_string(),
            world_position: super::super::types::GridPoint::new(x, y),
            direction: "Right".to_string(),
        }
    }

    fn two_ic_two_tap_design() -> (Vec<LaidOutPin>, DesignIndex) {
        // U1.gnd@(62,60), GU1 tap 9 away (own tap); U2.gnd@(80,60), GU2 tap
        // 6 away from GU1 (within a radius that WOULD reach GU1's own
        // synthetic pin if branch (f) were missing) but out of GU1's own
        // radius from U1.gnd.
        let laid_out_pins = vec![
            gnd_pin("U1", 62, 60),
            gnd_pin("U2", 80, 60),
            tap_pin("GU1", 71, 60),
            tap_pin("GU2", 78, 60),
        ];
        let mut instance_types = BTreeMap::new();
        instance_types.insert("U1".to_string(), "MiniIc".to_string());
        instance_types.insert("U2".to_string(), "MiniIc".to_string());
        instance_types.insert("GU1".to_string(), "GndFlag".to_string());
        instance_types.insert("GU2".to_string(), "GndFlag".to_string());
        let mut electrical_types = BTreeMap::new();
        electrical_types.insert(
            ("MiniIc".to_string(), "gnd".to_string()),
            "Ground".to_string(),
        );
        electrical_types.insert(
            ("GndFlag".to_string(), "pin".to_string()),
            "Passive".to_string(),
        );
        let mut net_tap_nets = BTreeMap::new();
        net_tap_nets.insert("GU1".to_string(), "GND".to_string());
        net_tap_nets.insert("GU2".to_string(), "GND".to_string());
        let mut net_electrical_types = BTreeMap::new();
        net_electrical_types.insert("GND".to_string(), "Ground".to_string());

        let design = DesignIndex {
            instance_types,
            electrical_types,
            net_tap_nets,
            net_electrical_types,
            existing_bind_taps: BTreeMap::new(),
            already_connected: std::collections::BTreeSet::new(),
        };
        (laid_out_pins, design)
    }

    #[test]
    fn test_build_separation_inputs_excludes_net_tap_synthetic_pins_branch_f() {
        let (laid_out_pins, design) = two_ic_two_tap_design();

        let (_, all_compatible_pins) =
            build_separation_inputs("GND", "U1", &laid_out_pins, &design, &[]);

        // GU2's own synthetic `pin` (instance_name "GU2") must NOT appear —
        // it is a net tap's own pin, excluded by branch (f), not a real IC
        // pin belonging to a "different parent instance".
        assert!(
            !all_compatible_pins
                .iter()
                .any(|(pin_ref, _)| pin_ref.instance_name == "GU2"),
            "branch (f): a net tap's own synthetic pin must never appear in \
             all_compatible_pins, regardless of proximity"
        );
        assert!(
            !all_compatible_pins
                .iter()
                .any(|(pin_ref, _)| pin_ref.instance_name == "GU1"),
            "branch (f) also excludes the candidate tap's OWN synthetic pin \
             (GU1 itself is a net tap, not a real IC)"
        );
        // U2.gnd (a real, different-parent IC pin) MUST still be present —
        // branch (f) only excludes tap-owned pins, not ordinary pins near a
        // tap.
        assert!(
            all_compatible_pins
                .iter()
                .any(|(pin_ref, _)| pin_ref.instance_name == "U2" && pin_ref.pin_name == "gnd"),
            "branch (f) must not over-exclude real IC pins"
        );
    }

    #[test]
    fn test_build_separation_inputs_without_branch_f_would_wrongly_include_tap_pins() {
        // Mutation-style regression: manually reproduce what
        // `all_compatible_pins` would contain WITHOUT the branch (f)
        // filter (`GndFlag` taps DO have real `instance_types`/
        // `electrical_types` entries in this fixture, matching production
        // — see `tap_pin`'s doc comment — so branch (g)'s defensive `None`
        // check cannot coincidentally mask branch (f)'s absence here).
        let (laid_out_pins, design) = two_ic_two_tap_design();
        let net_elec = design.net_electrical_types.get("GND");
        let unfiltered: Vec<PinRef> = laid_out_pins
            .iter()
            .filter(|p| p.instance_name != "U1")
            // NO branch (f) filter here, deliberately.
            .filter(|p| {
                !design
                    .already_connected
                    .contains(&(p.instance_name.clone(), p.pin_name.clone()))
            })
            .filter(|p| {
                let Some(inst_type) = design.instance_types.get(&p.instance_name) else {
                    return false;
                };
                let Some(pin_elec) = design
                    .electrical_types
                    .get(&(inst_type.clone(), p.pin_name.clone()))
                else {
                    return false;
                };
                electrical_types_compatible(net_elec.map(String::as_str), pin_elec)
            })
            .map(|p| PinRef {
                instance_name: p.instance_name.clone(),
                pin_name: p.pin_name.clone(),
            })
            .collect();
        // GndFlag's `pin` is `Passive`, which is compatible with the GND
        // net — without branch (f), GU1/GU2's own synthetic pins WOULD
        // leak into the candidate set (this is the literal reproduction of
        // the t53.0 round-1 BLOCKER: adjacent taps capturing each other's
        // synthetic pins).
        assert!(
            unfiltered.iter().any(|p| p.instance_name == "GU2"),
            "without branch (f), GU2's own synthetic pin WOULD wrongly \
             appear as a compatible candidate pin — this is exactly what \
             branch (f) in the real `build_separation_inputs` prevents"
        );
    }

    // ── build_separation_inputs: proposed_taps accumulation (rework round 2 BLOCKER) ──

    #[test]
    fn test_build_separation_inputs_includes_sibling_proposed_taps() {
        // §14.1 "他ピン側" is defined over 設計全体に存在する taps — a
        // sibling cluster tap already accepted earlier in the SAME
        // `detect_from_json` run is just as real a competitor for
        // `winning_tap_for_pin` as one already sitting in the parsed file.
        // `proposed_taps` must be folded into `all_bind_taps` so
        // `check_cluster_separation` (called by the geometry layer with
        // this same output) can detect a sibling proposal winning a
        // different parent's target pin.
        let (laid_out_pins, design) = two_ic_two_tap_design();
        let sibling_tap: BindTapEntry = (
            "cluster_tap_U2_GND".to_string(),
            super::super::types::GridPoint::new(74, 60),
            12.0,
        );

        let (all_bind_taps, _) = build_separation_inputs(
            "GND",
            "U1",
            &laid_out_pins,
            &design,
            std::slice::from_ref(&sibling_tap),
        );

        assert!(
            all_bind_taps
                .iter()
                .any(|(name, pos, radius)| name == "cluster_tap_U2_GND"
                    && *pos == sibling_tap.1
                    && (*radius - sibling_tap.2).abs() < f64::EPSILON),
            "a sibling cluster tap proposed earlier in the same run must \
             appear in all_bind_taps so it competes for 'winning_tap_for_pin' \
             just like a pre-existing file tap: {all_bind_taps:?}"
        );
    }

    #[test]
    fn test_build_separation_inputs_proposed_taps_does_not_duplicate_existing_tap_name() {
        // If a proposed tap shares a name with an already-existing file tap
        // (should not normally happen given `cluster_tap_...` naming, but
        // defensive against future name collisions), it must not be
        // double-counted in `all_bind_taps`.
        let (laid_out_pins, mut design) = two_ic_two_tap_design();
        design
            .existing_bind_taps
            .insert("GU1".to_string(), ("GND".to_string(), 9.0));
        let duplicate_proposal: BindTapEntry = (
            "GU1".to_string(),
            super::super::types::GridPoint::new(71, 60),
            9.0,
        );

        let (all_bind_taps, _) = build_separation_inputs(
            "GND",
            "U1",
            &laid_out_pins,
            &design,
            std::slice::from_ref(&duplicate_proposal),
        );

        let gu1_count = all_bind_taps
            .iter()
            .filter(|(name, _, _)| name == "GU1")
            .count();
        assert_eq!(
            gu1_count, 1,
            "a proposed tap sharing a name with an existing file tap must \
             not be double-counted: {all_bind_taps:?}"
        );
    }
}
