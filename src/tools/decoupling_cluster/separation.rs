//! §14.1/§14.2 coordinate math and the `check_cluster_separation` decision
//! procedure, transcribed verbatim from BD-Layout.md §14.1/§14.6.

use super::types::{GridPoint, PinRef};

// ── §14.2 coordinate math ───────────────────────────────────────────────────

/// `tap_place = target_pin_world_position + dir * tap_offset` (§14.2 "共有
/// タップの配置"). `dir` is the unit outward vector for the pin's edge
/// (`(-1,0)` Left, `(1,0)` Right, `(0,-1)` Up, `(0,1)` Down).
#[must_use]
pub fn compute_tap_place(
    target_pin_world_position: GridPoint,
    dir: (f64, f64),
    tap_offset: f64,
) -> GridPoint {
    let x = f64::from(target_pin_world_position.grid_x) + dir.0 * tap_offset;
    let y = f64::from(target_pin_world_position.grid_y) + dir.1 * tap_offset;
    // Grid coordinates are integers (§7 grid snap); round-to-nearest matches
    // `GridSystem::world_to_grid` for the whole-unit deltas this function
    // always produces (dir components are always exactly -1/0/1).
    GridPoint::new(x.round() as i32, y.round() as i32)
}

/// `bind_radius = manhattan(tap_pin_pos, target_ic_pin_pos) + margin`
/// (§14.1 "クラスタ分離の強制", regime v3). Both positions must be the
/// *pin* `world_position` (not the tap's `place:` origin) — see §14.2
/// "タップシンボルのピンオフセット".
#[must_use]
pub fn compute_cluster_bind_radius(
    tap_pin_pos: GridPoint,
    target_ic_pin_pos: GridPoint,
    margin: f64,
) -> f64 {
    let dx = (tap_pin_pos.grid_x - target_ic_pin_pos.grid_x).unsigned_abs();
    let dy = (tap_pin_pos.grid_y - target_ic_pin_pos.grid_y).unsigned_abs();
    f64::from(dx + dy) + margin
}

// ── §14.1 decision-procedure transcription ──────────────────────────────────

/// One `bind` tap in the design: `(tap_name, tap_pin_pos, radius)`.
pub type BindTapEntry = (String, GridPoint, f64);

/// One net-tap-compatible candidate pin in the design (excluding any net
/// tap's own synthetic pin — §14.1 branch (f), applied by the caller before
/// this list is built): `(pin_ref, pin_pos)`.
pub type CompatiblePinEntry = (PinRef, GridPoint);

/// Verbatim transcription of `net_tap_synth.rs:535-656`
/// (`collect_bind_candidates` + `emit_resolved_bindings`), restricted to a
/// single net (all entries in `all_bind_taps`/`all_compatible_pins` are
/// assumed same-net, type-compatible, and not `already_connected` — the
/// caller applies those filters, including branch (f), before calling this
/// function). Returns the winning tap name for `pin`, or `None` if `pin` has
/// zero candidates within radius.
///
/// This is the shared "who wins pin `p`" primitive used by both directions
/// of `check_cluster_separation`'s two-condition AND (§14.1 "対象ピン側" /
/// "他ピン側").
pub(super) fn winning_tap_for_pin(
    pin_pos: GridPoint,
    all_bind_taps: &[BindTapEntry],
) -> Option<String> {
    // Branch (a): radius filter.
    let mut candidates: Vec<(f64, &str)> = all_bind_taps
        .iter()
        .filter_map(|(tap_name, tap_pin_pos, radius)| {
            let distance = manhattan(*tap_pin_pos, pin_pos);
            (distance <= *radius).then_some((distance, tap_name.as_str()))
        })
        .collect();
    if candidates.is_empty() {
        return None;
    }
    // Branch (d): tie-break — distance ascending, then tap_id ascending.
    candidates.sort_by(|a, b| {
        a.0.partial_cmp(&b.0)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.1.cmp(b.1))
    });
    // Branch (c): winner = first after sort. (distinct_nets > 1 / branch (e)
    // does not apply here because the caller already restricted
    // `all_bind_taps` to a single net.)
    Some(candidates[0].1.to_string())
}

fn manhattan(a: GridPoint, b: GridPoint) -> f64 {
    f64::from((a.grid_x - b.grid_x).unsigned_abs() + (a.grid_y - b.grid_y).unsigned_abs())
}

/// §14.1 "事前チェック（MUST）"/§14.6 `check_cluster_separation`: decide
/// whether the candidate cluster tap (`tap_name` at `tap_pin_pos`, radius
/// `radius`) can be proposed as a `bind` tap without violating cluster
/// separation.
///
/// Evaluates the decision procedure transcribed in §14.1 twice:
/// - **対象ピン側**: the winner for `target_pin` (`target_pin_pos`) among
///   `all_bind_taps` must be `tap_name` itself.
/// - **他ピン側**: for every other same-net, type-compatible,
///   not-already-connected pin belonging to a *different* parent instance
///   (`all_compatible_pins` — branch (f) already excludes net-tap synthetic
///   pins, per the caller contract), the winner must NOT be `tap_name`.
///
/// Returns `true` only if both conditions hold.
#[must_use]
pub fn check_cluster_separation(
    tap_name: &str,
    tap_pin_pos: GridPoint,
    target_pin: &PinRef,
    target_pin_pos: GridPoint,
    radius: f64,
    all_bind_taps: &[BindTapEntry],
    all_compatible_pins: &[CompatiblePinEntry],
) -> bool {
    // Ensure `tap_name`'s own entry participates in the candidate set (the
    // caller is expected to include it, but the predicate must hold
    // regardless of ordering, and this keeps the function usable
    // standalone in tests).
    let taps_with_self: Vec<BindTapEntry> =
        if all_bind_taps.iter().any(|(name, _, _)| name == tap_name) {
            all_bind_taps.to_vec()
        } else {
            let mut v = all_bind_taps.to_vec();
            v.push((tap_name.to_string(), tap_pin_pos, radius));
            v
        };

    // 対象ピン側 (target pin side): the winner for the target pin must be
    // this tap.
    let target_winner = winning_tap_for_pin(target_pin_pos, &taps_with_self);
    if target_winner.as_deref() != Some(tap_name) {
        return false;
    }
    let _ = target_pin; // target_pin identifies *which* pin only; the
                        // separation predicate itself is purely
                        // positional (§14.1).

    // 他ピン側 (other pin side): no other-parent pin may pick this tap as
    // its winner.
    for (_, other_pos) in all_compatible_pins {
        if winning_tap_for_pin(*other_pos, &taps_with_self).as_deref() == Some(tap_name) {
            return false;
        }
    }

    true
}

#[cfg(test)]
mod tests {
    use super::super::types::{DEFAULT_BIND_MARGIN, DEFAULT_TAP_OFFSET};
    use super::*;

    // ── compute_tap_place ────────────────────────────────────────────────

    #[test]
    fn test_compute_tap_place_left_direction() {
        // §14.3 worked example: U1.vcc.world_position=(58,60), dir=(-1,0),
        // tap_offset=10 → VU1 place (48,60).
        let p = compute_tap_place(GridPoint::new(58, 60), (-1.0, 0.0), 10.0);
        assert_eq!(p, GridPoint::new(48, 60));
    }

    #[test]
    fn test_compute_tap_place_right_direction() {
        // §14.3 worked example: U1.gnd.world_position=(62,60), dir=(1,0),
        // tap_offset=10 → GU1 place (72,60).
        let p = compute_tap_place(GridPoint::new(62, 60), (1.0, 0.0), 10.0);
        assert_eq!(p, GridPoint::new(72, 60));
    }

    #[test]
    fn test_compute_tap_place_up_and_down() {
        assert_eq!(
            compute_tap_place(GridPoint::new(10, 10), (0.0, -1.0), 5.0),
            GridPoint::new(10, 5)
        );
        assert_eq!(
            compute_tap_place(GridPoint::new(10, 10), (0.0, 1.0), 5.0),
            GridPoint::new(10, 15)
        );
    }

    #[test]
    fn test_compute_tap_place_default_offset_matches_spec_constant() {
        assert!((DEFAULT_TAP_OFFSET - 10.0).abs() < f64::EPSILON);
    }

    // ── compute_cluster_bind_radius ─────────────────────────────────────

    #[test]
    fn test_compute_cluster_bind_radius_matches_worked_example() {
        // §14.5: VU1.pin=(48,61), U1.vcc=(58,60) → manhattan=11, margin=2 → 13.0
        let r = compute_cluster_bind_radius(GridPoint::new(48, 61), GridPoint::new(58, 60), 2.0);
        assert!((r - 13.0).abs() < 1e-9);
    }

    #[test]
    fn test_compute_cluster_bind_radius_gu1_matches_worked_example() {
        // §14.5: GU1.pin=(72,59), U1.gnd=(62,60) → manhattan=11, margin=2 → 13.0
        let r = compute_cluster_bind_radius(GridPoint::new(72, 59), GridPoint::new(62, 60), 2.0);
        assert!((r - 13.0).abs() < 1e-9);
    }

    #[test]
    fn test_compute_cluster_bind_radius_zero_margin_is_raw_manhattan() {
        let r = compute_cluster_bind_radius(GridPoint::new(0, 0), GridPoint::new(3, 4), 0.0);
        assert!((r - 7.0).abs() < 1e-9);
    }

    #[test]
    fn test_default_bind_margin_constant() {
        assert!((DEFAULT_BIND_MARGIN - 2.0).abs() < f64::EPSILON);
    }

    // ── check_cluster_separation: spec §14.1 branch-coverage sweep (a-f) ──
    //
    // Each case below mirrors a row of the §14.1 verification table,
    // restricted to the single-net predicate `check_cluster_separation`
    // covers (branch (e), cross-net E_BIND_001, is exercised at the
    // `detect_decoupling_clusters` integration level, not here, since this
    // predicate only ever receives same-net candidates per its contract).

    #[test]
    fn test_check_cluster_separation_row_a_radius_filter_excludes_far_pin() {
        // (a) radius filter: only tap itself in range of a distant pin means
        // no other pin is at risk — separation holds trivially since
        // nothing else competes.
        let target = PinRef {
            instance_name: "U1".to_string(),
            pin_name: "gnd".to_string(),
        };
        let ok = check_cluster_separation(
            "GU1",
            GridPoint::new(71, 59),
            &target,
            GridPoint::new(62, 60),
            5.0, // manhattan(GU1.pin, U1.gnd) = 10 > 5 → target pin NOT reachable
            &[],
            &[],
        );
        // Target pin itself is unreachable (winner is None, not GU1) → fails.
        assert!(!ok);
    }

    #[test]
    fn test_check_cluster_separation_row_c_distance_winner_no_tie() {
        // (c) distance-ascending winner, no tie: GU1 closer to U1.gnd than
        // GU2, and GU2 is out of range of U1.gnd anyway — separation holds.
        let target = PinRef {
            instance_name: "U1".to_string(),
            pin_name: "gnd".to_string(),
        };
        let ok = check_cluster_separation(
            "GU1",
            GridPoint::new(65, 59),
            &target,
            GridPoint::new(62, 60),
            15.0,
            &[("GU2".to_string(), GridPoint::new(71, 59), 15.0)],
            &[],
        );
        assert!(ok);
    }

    #[test]
    fn test_check_cluster_separation_row_d_tie_break_rejects_when_other_pin_ties_and_wins() {
        // (d) tap_id tie-break: reproduces §14.1 table row (d). GU1 wins
        // U1.gnd (its own target, no competition) but *also* wins U2.gnd on
        // a tie against GU2 (tap_id "GU1" < "GU2"). Since U2.gnd belongs to
        // a different parent instance, this must be rejected by the "他ピン側"
        // condition.
        let u1_gnd = GridPoint::new(62, 60);
        let u2_gnd = GridPoint::new(72, 70);
        let gu1_pin = GridPoint::new(72, 59); // manhattan to u1_gnd=11, to u2_gnd=11
        let gu2_pin = GridPoint::new(82, 69); // manhattan to u2_gnd=11

        let target = PinRef {
            instance_name: "U1".to_string(),
            pin_name: "gnd".to_string(),
        };
        let other_pins = vec![(
            PinRef {
                instance_name: "U2".to_string(),
                pin_name: "gnd".to_string(),
            },
            u2_gnd,
        )];
        let ok = check_cluster_separation(
            "GU1",
            gu1_pin,
            &target,
            u1_gnd,
            13.0,
            &[("GU2".to_string(), gu2_pin, 13.0)],
            &other_pins,
        );
        assert!(!ok);
    }

    #[test]
    fn test_check_cluster_separation_row_f_tap_owned_pin_excluded_from_other_pins() {
        // (f) tap-owned-pin exclusion: the caller must not include another
        // tap's own synthetic pin in `all_compatible_pins`. This test
        // verifies that when the caller correctly omits it (as required by
        // the contract), two nearby taps with overlapping radii do NOT
        // reject each other — mirroring `row_f_tapexcl.aelm` in §14.1.
        let u1_gnd = GridPoint::new(64, 60);
        let gu1_pin = GridPoint::new(72, 59);
        let gu2_pin = GridPoint::new(78, 59);
        let target = PinRef {
            instance_name: "U1".to_string(),
            pin_name: "gnd".to_string(),
        };
        // `all_compatible_pins` is empty — per the contract, GU2's own
        // synthetic pin is excluded by the caller (branch (f)), so it must
        // never appear here.
        let ok = check_cluster_separation(
            "GU1",
            gu1_pin,
            &target,
            u1_gnd,
            13.0,
            &[("GU2".to_string(), gu2_pin, 13.0)],
            &[],
        );
        assert!(ok);
    }

    #[test]
    fn test_check_cluster_separation_asym_engulfs_and_loses_contest() {
        // §14.1 non-tie sweep row `asym_gu1_engulfs_u2_gnd_and_wins_contest`:
        // GU1's wide radius reaches U2.gnd, and since the competing tap GU2
        // is out of its own range of U2.gnd, GU1 wins U2.gnd too — real
        // cross-bind, must be rejected. Coordinates are a minimal
        // relationship-preserving reconstruction of the spec table (exact
        // absolute coordinates are not load-bearing, only the relative
        // distances: GU1→U1.gnd=0 (self), GU1→U2.gnd=12 (in range),
        // GU2→U2.gnd=49 (out of GU2's own radius 3)).
        let target = PinRef {
            instance_name: "U1".to_string(),
            pin_name: "gnd".to_string(),
        };
        let u1_gnd = GridPoint::new(0, 0);
        let u2_gnd = GridPoint::new(12, 0); // distance 12 from GU1 at origin
        let gu1_pin = GridPoint::new(0, 0);
        let gu2_pin = GridPoint::new(12, 49); // distance 49 from u2_gnd, out of its own radius 3

        let other_pins = vec![(
            PinRef {
                instance_name: "U2".to_string(),
                pin_name: "gnd".to_string(),
            },
            u2_gnd,
        )];
        let ok = check_cluster_separation(
            "GU1",
            gu1_pin,
            &target,
            u1_gnd,
            12.0,
            &[("GU2".to_string(), gu2_pin, 3.0)],
            &other_pins,
        );
        assert!(
            !ok,
            "GU1 must be rejected: it wins U2.gnd (real cross-bind)"
        );
    }

    #[test]
    fn test_check_cluster_separation_asym_safe_wide_radius_but_correct_nearest() {
        // §14.1 sweep row `asym_safe_wide_radius_but_correct_nearest`
        // (verbatim distances from the spec table): GU1→U1.gnd=9,
        // GU1→U2.gnd=15, GU2→U1.gnd=13, GU2→U2.gnd=11, both radius=20. Both
        // taps' radii reach the other IC's pin, but each pin still prefers
        // its own strictly-nearer tap — separation holds (no cross-bind).
        let target = PinRef {
            instance_name: "U1".to_string(),
            pin_name: "gnd".to_string(),
        };
        let u1_gnd = GridPoint::new(0, 0);
        let u2_gnd = GridPoint::new(0, 24);
        let gu1_pin = GridPoint::new(0, 9); // →u1_gnd=9, →u2_gnd=15
        let gu2_pin = GridPoint::new(0, 13); // →u1_gnd=13, →u2_gnd=11

        let other_pins = vec![(
            PinRef {
                instance_name: "U2".to_string(),
                pin_name: "gnd".to_string(),
            },
            u2_gnd,
        )];
        let ok = check_cluster_separation(
            "GU1",
            gu1_pin,
            &target,
            u1_gnd,
            20.0,
            &[("GU2".to_string(), gu2_pin, 20.0)],
            &other_pins,
        );
        assert!(ok);
    }
}
