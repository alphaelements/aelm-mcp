//! §14.6 core types and constants for decoupling cluster suggestions.

use std::collections::BTreeMap;

use serde::Serialize;

// ── §14.6 constants ─────────────────────────────────────────────────────────

/// Default distance (grid units) from the target IC's bounding-box edge to
/// the cluster's baseline (capacitor row centerline). §14.2.
pub const DEFAULT_CLUSTER_OFFSET: f64 = 6.0;

/// Default pitch (grid units) between adjacent capacitors in a cluster row.
/// §14.2.
pub const DEFAULT_CLUSTER_PITCH: f64 = 3.0;

/// Default distance (grid units) from the target IC pin to the shared tap,
/// along the pin's edge-outward direction. §14.2.
pub const DEFAULT_TAP_OFFSET: f64 = 10.0;

/// Default margin (grid units) added to the raw Manhattan reach when
/// computing `bind_radius`. §14.1.
pub const DEFAULT_BIND_MARGIN: f64 = 2.0;

// ── §14.6 core types ─────────────────────────────────────────────────────────

/// `(parent_instance_name, net_name)` — the clustering unit (§14.1).
pub type ClusterKey = (String, String);

/// Integer grid coordinate, mirrors `aelm_ir::GridPoint`'s JSON shape
/// (`{"grid_x": i32, "grid_y": i32}`) without pulling in the `aelm-ir` crate
/// dependency (§14.6 "データソース" — `aelm-mcp` stays a thin CLI wrapper).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct GridPoint {
    pub grid_x: i32,
    pub grid_y: i32,
}

impl GridPoint {
    #[must_use]
    pub const fn new(grid_x: i32, grid_y: i32) -> Self {
        Self { grid_x, grid_y }
    }
}

/// Reference to a specific pin on a placed instance (`instance.pin`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct PinRef {
    pub instance_name: String,
    pub pin_name: String,
}

/// A single tap's shared-tap suggestion within a `ClusterSuggestion`
/// (§14.5 JSON contract: `shared_taps[*]`).
#[derive(Debug, Clone, Serialize)]
pub struct SharedTap {
    pub tap_position: (i32, i32),
    pub bind_radius: f64,
}

/// One physical shared rail in a decoupling bank.  The points are grid
/// coordinates that the applying client must preserve as `via:` waypoints;
/// they are not decorative lines.
#[derive(Debug, Clone, Serialize)]
pub struct DecouplingRail {
    pub net_name: String,
    pub start: GridPoint,
    pub end: GridPoint,
    pub junctions: Vec<GridPoint>,
}

/// A normal electrical connection plus the waypoints that make it join a
/// shared rail.  This stays separate from `cap_to_tap_connections` for
/// backwards compatibility with callers that only understand endpoint pairs.
#[derive(Debug, Clone, Serialize)]
pub struct RoutedConnection {
    pub from: String,
    pub to: String,
    pub via: Vec<GridPoint>,
}

/// The schematic topology of a decoupling-capacitor bank.  A bank is a
/// parallel circuit, not a visual `block()` container: the two rails and all
/// their junctions are ordinary electrical wiring.
#[derive(Debug, Clone, Serialize)]
pub struct DecouplingRailBank {
    pub orientation: String,
    pub capacitor_rotation: i32,
    pub power_rail: DecouplingRail,
    pub return_rail: DecouplingRail,
    pub routed_connections: Vec<RoutedConnection>,
}

/// Per-`(parent_instance_name, net_name)` decoupling cluster placement
/// suggestion (§14.5 JSON contract example).
#[derive(Debug, Clone, Serialize)]
pub struct ClusterSuggestion {
    pub parent_instance: String,
    pub net_name: String,
    pub decoupling_pins: Vec<String>,
    pub suggested_edge: String,
    pub suggested_orientation: String,
    pub cap_positions: Vec<(i32, i32)>,
    /// Capacitors in a horizontal rail bank are vertical symbols, so their
    /// p1/p2 pins meet the upper/lower rail respectively.
    pub capacitor_rotation: i32,
    pub shared_taps: BTreeMap<String, SharedTap>,
    pub cap_to_tap_connections: Vec<(String, String)>,
    /// Complete rail geometry and `via:` hints for an applicable bank.
    /// `None` means the detector could not resolve a complementary net, so
    /// emitting a one-legged capacitor would be unsafe.
    pub rail_bank: Option<DecouplingRailBank>,
    /// Existing `instances{}` entries this suggestion's `shared_taps` +
    /// `cap_to_tap_connections` REPLACE — the manually-wired capacitor(s)
    /// (and their dedicated net taps, when present) that `detect_from_json`
    /// found already directly wiring `decoupling_pins`. Applying this
    /// suggestion means: delete each name here (its `instances{}` entry AND
    /// every `connections{}` line mentioning it) before adding the
    /// suggested instances/connections — leaving the old wiring in place
    /// keeps the IC pin `already_connected` to the superseded capacitor,
    /// which starves the new shared tap of any candidate pin (§14.3, t53.2
    /// rework round 3 BLOCKER: a suggestion is a REPLACEMENT for existing
    /// manual wiring, never a pure addition to it).
    pub superseded_instances: Vec<String>,
    /// Deprecated compatibility guidance. A frameless `block()` can own
    /// relative positions, but it is never a substitute for [`Self::rail_bank`]
    /// and must not be used as the rendered representation of a bank.
    pub suggested_wrapper: Option<String>,
}

/// User-adjustable distance parameters (t53.3). Falls back to the §14.2/§14.6
/// defaults for any field left `None`.
#[derive(Debug, Clone, Copy, Default)]
pub struct ClusterParams {
    pub cluster_offset: Option<f64>,
    pub cluster_pitch: Option<f64>,
    pub tap_offset: Option<f64>,
}

impl ClusterParams {
    #[must_use]
    pub fn cluster_offset(&self) -> f64 {
        self.cluster_offset.unwrap_or(DEFAULT_CLUSTER_OFFSET)
    }

    #[must_use]
    pub fn cluster_pitch(&self) -> f64 {
        self.cluster_pitch.unwrap_or(DEFAULT_CLUSTER_PITCH)
    }

    #[must_use]
    pub fn tap_offset(&self) -> f64 {
        self.tap_offset.unwrap_or(DEFAULT_TAP_OFFSET)
    }
}
