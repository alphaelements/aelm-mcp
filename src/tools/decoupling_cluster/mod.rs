//! Decoupling cluster auto-placement suggestions (t53.2/t53.3/t53.4,
//! `wiki/Specification/BD-Layout.md` §14).
//!
//! This module implements `detect_decoupling_clusters`, called from
//! [`super::advanced::suggest_placement`]. The names, constants, and
//! decision procedure below are transcribed verbatim from §14.1/§14.2/§14.6
//! of the spec — this is intentional; do not invent alternative logic (see
//! §14.1 "決定手続きの逐語転写" for why round 1-4 reworks happened).
//!
//! Data source: `aelm layout --json` (component/pin `world_position`), which
//! carries real grid coordinates that `aelm parse --json` does not. Both
//! `parse --json` (for `electrical_type`, `nets`, `connections`) and
//! `layout --json` (for `world_position`) are consulted — see
//! `detect_decoupling_clusters` (in [`suggest`]).
//!
//! Split across submodules to respect the 500-line file limit:
//! - [`types`]: §14.6 constants, `GridPoint`, `PinRef`, `ClusterSuggestion`,
//!   `ClusterParams`.
//! - [`separation`]: §14.1/§14.2 coordinate math and the
//!   `check_cluster_separation` decision-procedure transcription.
//! - [`extract`]: JSON extraction from `parse --json`/`layout --json`.
//! - [`detect`]: the §14.5 point-4 decoupling-pin detection heuristic.
//! - [`design_index`][]: `DesignIndex` (bundled parse-derived lookup
//!   tables) and the §14.1 "事前チェック" input builder that reads it.
//! - [`geometry`]: pure §14.2 coordinate math (edge/perp vectors, cap-row
//!   placement) and `compute_net_leg` (per-net tap geometry + separation
//!   verdict).
//! - [`suggest`]: cluster grouping, complementary-net pairing (§14.3 MUST
//!   both-legs-atomic), and the `detect_decoupling_clusters` orchestrator.
//! - [`wrapper`]: t65 `suggested_wrapper` — the guidance-only `block(shape:
//!   none) { instances {...} } ` DSL snippet generator (t54/t54.1).

mod design_index;
mod detect;
mod extract;
mod geometry;
mod separation;
mod suggest;
mod types;
mod wrapper;

pub use separation::check_cluster_separation;
pub use suggest::{detect_decoupling_clusters, detect_from_json};
pub use types::{
    ClusterKey, ClusterParams, ClusterSuggestion, DecouplingRail, DecouplingRailBank, GridPoint,
    PinRef, RoutedConnection, SharedTap, DEFAULT_BIND_MARGIN, DEFAULT_CLUSTER_OFFSET,
    DEFAULT_CLUSTER_PITCH, DEFAULT_TAP_OFFSET,
};

// `compute_tap_place`/`compute_cluster_bind_radius` are re-exported for
// external testability per §14.6's naming contract, even though
// `detect_decoupling_clusters` (the only production caller) reaches them
// through `suggest`'s internal `use super::separation::*`.
pub use separation::{compute_cluster_bind_radius, compute_tap_place};
