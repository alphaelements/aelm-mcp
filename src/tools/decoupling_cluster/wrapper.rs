//! t65: guidance-only `block(shape: none) { instances {...} } ` DSL snippet
//! generation for `ClusterSuggestion::suggested_wrapper` — wraps a cluster
//! suggestion's synthesized `cap_positions` instances in the t54 group
//! mechanism / t54.1 frameless block variant
//! (`wiki/Specification/BD-BlockDiagram.md` §6.5), so the caller/AI agent
//! can optionally group the recommended capacitors visually without a
//! second round-trip to look up the syntax. Split into its own submodule
//! (rather than growing [`super::suggest`], already over the 500-line file
//! limit) to keep this self-contained unit separately testable.

use std::fmt::Write as _;

/// Build the `NAME: block(shape: none) { instances {...} } ` snippet
/// wrapping `cap_positions`' synthesized cap instances for one cluster
/// suggestion. Cap instance names follow the exact
/// `cluster_cap_{parent_instance}_{net_name}_{n}` pattern
/// `super::suggest::both_legs_atomic`/
/// `super::suggest::build_leg_with_existing_complementary_tap` use for
/// `cap_to_tap_connections`, so callers can cross-reference both fields.
///
/// `block(shape: none) { ... }` MUST be a NAMED instance (verified via the
/// real `aelm check` CLI, `E001`: "expected ... `block_instance` ..." — a
/// bare unnamed `block(shape: none) { ... }` statement is a grammar error), per
/// `wiki/Specification/BD-BlockDiagram.md` §6.5.1's `CLUSTER: block(shape:
/// none) { ... }` worked example. The wrapper name is derived from
/// `parent_instance`/`net_name` (`cluster_{parent_instance}_{net_name}`) so
/// it is unique across clusters in the same `detect_from_json` run, matching
/// how `cluster_cap_*`/`cluster_tap_*` are already namespaced.
///
/// Returns `None` when `cap_positions` is empty (no capacitor was
/// synthesized for this cluster, e.g. no complementary net resolvable —
/// §14.3 MUST) since there is nothing to wrap.
///
/// The `place:` coordinates reuse `cap_positions`' absolute grid values
/// as-is even though §6.5.2 nests them in the block's LOCAL coordinate
/// system — this snippet is copy/paste guidance for a human or AI author to
/// adapt, not a machine-applied patch, and starting from the already-
/// computed absolute row keeps the suggestion self-consistent with
/// `cap_positions`/`cap_to_tap_connections` without re-deriving a second,
/// possibly-diverging local-coordinate story.
pub(super) fn build_shape_none_wrapper(
    parent_instance: &str,
    net_name: &str,
    cap_positions: &[(i32, i32)],
) -> Option<String> {
    if cap_positions.is_empty() {
        return None;
    }
    let mut body = String::new();
    for (n, (x, y)) in cap_positions.iter().enumerate() {
        let cap_name = format!("cluster_cap_{parent_instance}_{net_name}_{n}");
        // `write!`/`writeln!` to a `String` never fails (`fmt::Error` only
        // comes from trait objects/`io` sinks); discarding the `Result` here
        // follows this crate's existing convention for the same infallible
        // case (see `tools::generate`'s `let _ = writeln!(...)` calls).
        let _ = writeln!(
            body,
            "        {cap_name}: Capacitor(value: 100n) place: ({x}, {y})"
        );
    }
    Some(format!(
        "cluster_{parent_instance}_{net_name}: block(shape: none) {{\n    instances {{\n{body}    }}\n}}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_build_shape_none_wrapper_empty_cap_positions_returns_none() {
        assert_eq!(build_shape_none_wrapper("U1", "VCC_3V3", &[]), None);
    }

    #[test]
    fn test_build_shape_none_wrapper_single_cap_names_and_places_it() {
        let wrapper = build_shape_none_wrapper("U1", "VCC_3V3", &[(52, 60)])
            .expect("non-empty cap_positions must produce a wrapper");
        // `block(shape: none) { ... }` MUST be a NAMED instance — a bare
        // unnamed statement is an `E001` grammar error (verified via the
        // real `aelm check` CLI, see `tests/integration.rs`'s
        // `test_suggest_placement_decoupling_cluster_wrapper_snippet_parses`).
        assert!(wrapper.starts_with("cluster_U1_VCC_3V3: block(shape: none) {"));
        assert!(wrapper.contains("instances {"));
        assert!(
            wrapper.contains("cluster_cap_U1_VCC_3V3_0: Capacitor(value: 100n) place: (52, 60)")
        );
    }

    #[test]
    fn test_build_shape_none_wrapper_multiple_caps_are_all_named_with_distinct_index() {
        let wrapper = build_shape_none_wrapper("U1", "VCC_3V3", &[(52, 57), (52, 60), (52, 63)])
            .expect("non-empty cap_positions must produce a wrapper");
        assert!(
            wrapper.contains("cluster_cap_U1_VCC_3V3_0: Capacitor(value: 100n) place: (52, 57)")
        );
        assert!(
            wrapper.contains("cluster_cap_U1_VCC_3V3_1: Capacitor(value: 100n) place: (52, 60)")
        );
        assert!(
            wrapper.contains("cluster_cap_U1_VCC_3V3_2: Capacitor(value: 100n) place: (52, 63)")
        );
    }
}
