//! §14.2 pure coordinate math: edge/perp vectors, IC bounding-box half
//! extent, cap-row placement, and [`compute_net_leg`] (the §14.1/§14.2 tap
//! geometry + separation verdict for a single net's target pin). Split out
//! of [`super::suggest`] to respect the 500-line file limit — everything
//! here is pure geometry with no `DecouplingPin`/cluster-grouping concerns.

use serde_json::Value;

use std::collections::BTreeMap;

use super::design_index::{build_separation_inputs, pin_has_cross_net_ambiguity, DesignIndex};
use super::extract::LaidOutPin;
use super::separation::{
    check_cluster_separation, compute_cluster_bind_radius, compute_tap_place, BindTapEntry,
};
use super::types::{ClusterParams, GridPoint, PinRef, DEFAULT_BIND_MARGIN};

/// Outward unit vector for a `PinDirection` string, as used by §14.2's
/// `edge_offset`/`base_point`/`tap_place` formulas.
pub(super) fn edge_dir(direction: &str) -> (f64, f64) {
    match direction {
        "Left" => (-1.0, 0.0),
        "Right" => (1.0, 0.0),
        "Up" => (0.0, -1.0),
        "Down" => (0.0, 1.0),
        _ => (0.0, 0.0),
    }
}

/// §14.2 "列方向を dir と直交するベクトル perp": Left/Right clusters stack
/// vertically (`perp = (0,1)`), Top/Bottom clusters stack horizontally
/// (`perp = (1,0)`).
pub(super) fn perp_dir(direction: &str) -> (f64, f64) {
    match direction {
        "Left" | "Right" => (0.0, 1.0),
        "Up" | "Down" => (1.0, 0.0),
        _ => (0.0, 0.0),
    }
}

pub(super) fn orientation_for(direction: &str) -> &'static str {
    match direction {
        "Left" | "Right" => "vertical",
        _ => "horizontal",
    }
}

/// Find the IC component's own centre (`position`) from `layout --json`.
pub(super) fn component_position(layout_data: &Value, instance_name: &str) -> Option<GridPoint> {
    layout_data
        .get("layout")
        .and_then(|l| l.get("components"))
        .and_then(Value::as_array)?
        .iter()
        .find(|c| c.get("instance_name").and_then(Value::as_str) == Some(instance_name))
        .and_then(|c| c.get("position"))
        .and_then(|p| {
            let gx = p.get("grid_x").and_then(Value::as_i64)?;
            let gy = p.get("grid_y").and_then(Value::as_i64)?;
            Some(GridPoint::new(gx as i32, gy as i32))
        })
}

/// §14.2 "座標計算式" — `ic_half_extent(dir)` derived from the observed pin
/// position, since no standalone bounding-box API exists yet (§14.2, §14.6
/// "既存配置ロジックとの接続点"): `|pin.world_position - ic_center|` along
/// the `dir` axis.
pub(super) fn ic_half_extent(ic_center: GridPoint, pin_pos: GridPoint, direction: &str) -> f64 {
    match direction {
        "Left" | "Right" => f64::from((pin_pos.grid_x - ic_center.grid_x).unsigned_abs()),
        _ => f64::from((pin_pos.grid_y - ic_center.grid_y).unsigned_abs()),
    }
}

/// §14.2 `cap_position[n] = base_point + perp * (cluster_pitch * n) - perp *
/// (cluster_pitch * (num_caps - 1) / 2)`.
pub(super) fn cap_position(
    base_point: (f64, f64),
    perp: (f64, f64),
    pitch: f64,
    n: usize,
    num_caps: usize,
) -> (i32, i32) {
    #[allow(
        clippy::cast_precision_loss,
        reason = "cluster cap counts are small (single/double digits); precision loss is not reachable"
    )]
    let centering = pitch * (num_caps as f64 - 1.0) / 2.0;
    #[allow(
        clippy::cast_precision_loss,
        reason = "cluster cap counts are small (single/double digits); precision loss is not reachable"
    )]
    let offset = pitch * n as f64 - centering;
    let x = base_point.0 + perp.0 * offset;
    let y = base_point.1 + perp.1 * offset;
    (x.round() as i32, y.round() as i32)
}

/// §14.2 cap-row placement for a cluster's single synthesized capacitor
/// slot (`num_caps` fixed at 1, see `suggest::build_cluster_suggestion`'s
/// doc).
///
/// `sibling_index` (§14.1 MAJOR, rework round 2: an IC with multiple
/// distinct power nets yields one cluster per net, §14.1 "1つのICが複数の
/// 異なる電源ネットを持つ場合は、ネットごとに別クラスタになる") is the
/// 0-based position of this cluster among every OTHER cluster already
/// emitted for the same `(parent_instance, suggested_edge)` pair in this
/// `detect_from_json` run — advancing the row by `cluster_pitch *
/// sibling_index` along `perp` so multiple same-parent, same-edge clusters
/// (e.g. two power rails both landing on the IC's `Left` edge) never place
/// their cap rows at the identical grid position.
pub(super) fn cluster_cap_positions(
    ic_center: GridPoint,
    representative: &LaidOutPin,
    suggested_edge: &'static str,
    params: ClusterParams,
    sibling_index: usize,
) -> Vec<(i32, i32)> {
    let dir = edge_dir(suggested_edge);
    let perp = perp_dir(suggested_edge);
    let half_extent = ic_half_extent(ic_center, representative.world_position, suggested_edge);
    let edge_offset = half_extent + params.cluster_offset();
    #[allow(
        clippy::cast_precision_loss,
        reason = "sibling cluster counts per parent are small (single/double digits); precision loss is not reachable"
    )]
    let sibling_offset = params.cluster_pitch() * sibling_index as f64;
    let base_point = (
        f64::from(ic_center.grid_x) + dir.0 * edge_offset + perp.0 * sibling_offset,
        f64::from(ic_center.grid_y) + dir.1 * edge_offset + perp.1 * sibling_offset,
    );
    let num_caps = 1usize;
    (0..num_caps)
        .map(|n| cap_position(base_point, perp, params.cluster_pitch(), n, num_caps))
        .collect()
}

/// One net's resolved tap geometry + §14.1 separation verdict within a
/// [`super::types::ClusterSuggestion`] — either the primary net (has a
/// detected `DecouplingPin` group) or the complementary net (resolved
/// structurally via `detect::resolve_pin_net`, §14.3 "危険性 MUST").
pub(super) struct NetLeg {
    pub(super) net_name: String,
    pub(super) target_pin: PinRef,
    pub(super) tap_place: GridPoint,
    pub(super) bind_radius: f64,
    pub(super) separation_ok: bool,
}

/// Input bundle for [`compute_net_leg`] — one net's target pin identity +
/// geometry, kept as a struct purely to stay under clippy's argument-count
/// lint (the individual fields have no independent lifecycle of their own).
pub(super) struct NetLegSpec<'a> {
    pub(super) parent_instance: &'a str,
    pub(super) net_name: &'a str,
    pub(super) target_pin_name: &'a str,
    pub(super) target_pin_pos: GridPoint,
    pub(super) suggested_edge: &'static str,
    pub(super) tap_name: &'a str,
}

/// Compute a [`NetLeg`] (§14.1/§14.2 tap geometry + separation verdict) for
/// `spec.net_name`'s `spec.target_pin_name` on `spec.parent_instance`.
/// `spec.tap_name` must be globally unique per net within the suggestion
/// (see call sites).
///
/// `proposed_taps_by_net` is the running per-net accumulator of every
/// sibling cluster tap already accepted earlier in the same
/// `detect_from_json` run, keyed by net (§14.1 "他ピン側" is defined over
/// 設計全体に存在する taps, enforced at 提案生成時 — rework round 2
/// BLOCKER; see `design_index::build_separation_inputs`). Kept per-net
/// (rather than the flat single-net `Vec` earlier rounds used) so this
/// function can ALSO check §14.1 branch (e) / `E_BIND_001` cross-net
/// ambiguity (rework round 4 BLOCKER) across every net at once — a leg is
/// only `separation_ok` when BOTH the single-net separation predicate holds
/// AND the target pin has no candidate spanning more than one net.
pub(super) fn compute_net_leg(
    spec: &NetLegSpec<'_>,
    params: ClusterParams,
    laid_out_pins: &[LaidOutPin],
    design: &DesignIndex,
    proposed_taps_by_net: &BTreeMap<String, Vec<BindTapEntry>>,
) -> NetLeg {
    let NetLegSpec {
        parent_instance,
        net_name,
        target_pin_name,
        target_pin_pos,
        suggested_edge,
        tap_name,
    } = *spec;
    let dir = edge_dir(suggested_edge);
    let tap_place = compute_tap_place(target_pin_pos, dir, params.tap_offset());
    // The tap's own pin position after grid snap has a template-specific
    // offset (§14.2 "タップシンボルのピンオフセット", up to ±1 grid unit).
    // Since this suggestion has not been materialized into a real tap
    // instance yet, the offset cannot be read from `layout --json` (no such
    // component exists). Conservatively assume the worst-case ±1 unit
    // offset is already absorbed by `DEFAULT_BIND_MARGIN` (§14.2: "marginは
    // ...この未考慮だったタップ側±1オフセットを吸収する役割を実質的に
    // 兼ねている") and compute bind_radius directly from `tap_place` vs the
    // target pin position.
    let bind_radius = compute_cluster_bind_radius(tap_place, target_pin_pos, DEFAULT_BIND_MARGIN);

    let empty = Vec::new();
    let proposed_taps = proposed_taps_by_net.get(net_name).unwrap_or(&empty);

    // §14.1/§14.6 MUST: verify cluster separation before proposing
    // `shared_taps`. `check_cluster_separation` needs `tap_pin_pos` — the
    // tap's *pin* position, offset by up to ±1 grid unit from `tap_place`
    // per §14.2; no materialized tap exists yet, so `tap_place` itself is
    // the conservative stand-in (same ±1 uncertainty `DEFAULT_BIND_MARGIN`
    // already absorbs for `bind_radius` above).
    let (all_bind_taps, all_compatible_pins) = build_separation_inputs(
        net_name,
        parent_instance,
        laid_out_pins,
        design,
        proposed_taps,
    );
    let target_pin = PinRef {
        instance_name: parent_instance.to_string(),
        pin_name: target_pin_name.to_string(),
    };
    let single_net_separation_ok = check_cluster_separation(
        tap_name,
        tap_place,
        &target_pin,
        target_pin_pos,
        bind_radius,
        &all_bind_taps,
        &all_compatible_pins,
    );

    // §14.1 branch (e): even if this net's own separation check holds, the
    // target pin must not ALSO be reachable by a different net's tap
    // (existing or proposed this run) — that is `E_BIND_001` at
    // materialization time, and the pin ends up unconnected regardless of
    // which tap "won" the single-net check.
    let mut all_taps_by_net =
        super::design_index::all_taps_by_net(laid_out_pins, design, proposed_taps_by_net);
    all_taps_by_net
        .entry(net_name.to_string())
        .or_default()
        .push((tap_name.to_string(), tap_place, bind_radius));
    let cross_net_ambiguous = pin_has_cross_net_ambiguity(target_pin_pos, &all_taps_by_net);

    let separation_ok = single_net_separation_ok && !cross_net_ambiguous;

    NetLeg {
        net_name: net_name.to_string(),
        target_pin,
        tap_place,
        bind_radius,
        separation_ok,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_edge_dir_and_perp_dir_are_orthogonal() {
        for d in ["Left", "Right", "Up", "Down"] {
            let (ex, ey) = edge_dir(d);
            let (px, py) = perp_dir(d);
            assert!(
                (ex * px + ey * py).abs() < f64::EPSILON,
                "dir/perp must be orthogonal for {d}"
            );
        }
    }

    #[test]
    fn test_orientation_for_left_right_is_vertical() {
        assert_eq!(orientation_for("Left"), "vertical");
        assert_eq!(orientation_for("Right"), "vertical");
        assert_eq!(orientation_for("Up"), "horizontal");
        assert_eq!(orientation_for("Down"), "horizontal");
    }

    #[test]
    fn test_cap_position_single_cap_sits_at_base_point() {
        let p = cap_position((52.0, 60.0), (0.0, 1.0), 3.0, 0, 1);
        assert_eq!(p, (52, 60));
    }

    #[test]
    fn test_cap_position_three_caps_matches_worked_example() {
        // §14.3 worked example: base_point=(52,60), perp=(0,1), pitch=3, 3 caps
        // -> (52,57), (52,60), (52,63).
        let positions: Vec<(i32, i32)> = (0..3)
            .map(|n| cap_position((52.0, 60.0), (0.0, 1.0), 3.0, n, 3))
            .collect();
        assert_eq!(positions, vec![(52, 57), (52, 60), (52, 63)]);
    }
}
