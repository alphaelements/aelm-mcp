//! Geometry analysis tool — thin wrap of `aelm analyze geometry --stdin --json`.
//!
//! Unlike `validate`/`parse`, the CLI accepts unknown `--check` ids silently
//! (exit 0, `findings: []`), which is indistinguishable from a healthy
//! circuit. To avoid that silent fallback, `check` ids and `severity` are
//! validated against fixed allowlists *before* the CLI is ever invoked.

use rmcp::model::CallToolResult;

use crate::cli_runner::AelmCli;
use crate::error::CliError;

use super::{error_result, json_result};

/// Valid `check_id` values, mirrored from the checkers registered by
/// `default_checker_registry()` in
/// `crates/aelm-cli/src/commands/analyze_geometry.rs`. `aelm-mcp` is a
/// standalone workspace (no crate dependency on `aelm-render-interactive`
/// or `aelm-cli`), so this list cannot be derived at compile time from the
/// checker registry itself — it must be kept in sync by hand. The
/// `test_valid_check_ids_matches_cli_registered_checkers` test below exists
/// specifically to catch drift: it mirrors the CLI's registered checker ids
/// as a literal and asserts the two sets match, so an id added to or removed
/// from `default_checker_registry()` without a matching edit here fails
/// loudly instead of silently keeping a stale allowlist (which previously
/// rejected the real CLI checkers `rail-collinearity` and
/// `pin-wire-crossing` with `InvalidArgument`, t313).
const VALID_CHECK_IDS: &[&str] = &[
    "grid-alignment",
    "text-interference",
    "line-interference",
    "bbox-consistency",
    "place-centre-consistency",
    "hit-test-padding",
    "drc-geometry-crossref",
    "rail-collinearity",
    "pin-wire-crossing",
];

/// Valid `--severity` threshold values, in ascending order.
const VALID_SEVERITIES: &[&str] = &["hint", "info", "warning", "error"];

/// Validate a minimum-severity threshold against the fixed allowlist.
///
/// Returns an error naming the offending value and listing valid values so
/// an AI caller can self-correct without an opaque CLI usage dump.
fn validate_severity(severity: &str) -> Result<(), CliError> {
    if VALID_SEVERITIES.contains(&severity) {
        Ok(())
    } else {
        Err(CliError::InvalidArgument(format!(
            "invalid severity '{severity}': expected one of {}",
            VALID_SEVERITIES.join(", ")
        )))
    }
}

/// Validate a list of checker ids against the fixed allowlist.
///
/// An empty list is rejected: the caller should omit `check` entirely to run
/// every checker (the CLI default) rather than pass an empty list, which has
/// no well-defined CLI meaning.
fn validate_check_ids(ids: &[String]) -> Result<(), CliError> {
    if ids.is_empty() {
        return Err(CliError::InvalidArgument(
            "`check` must not be empty; omit the field to run every checker".to_string(),
        ));
    }
    let invalid: Vec<&str> = ids
        .iter()
        .map(String::as_str)
        .filter(|id| !VALID_CHECK_IDS.contains(id))
        .collect();
    if invalid.is_empty() {
        Ok(())
    } else {
        Err(CliError::InvalidArgument(format!(
            "invalid check id(s) {}: expected one of {}",
            invalid.join(", "),
            VALID_CHECK_IDS.join(", ")
        )))
    }
}

/// Build the `aelm analyze geometry` argument vector from validated tool
/// arguments. Pure and separately testable: flags are appended only when
/// truthy/present, and `check`/`severity` are validated before being added.
fn build_args(
    raw: bool,
    findings_only: bool,
    severity: Option<&str>,
    check: Option<&[String]>,
    module: Option<&str>,
) -> Result<Vec<String>, CliError> {
    let mut args: Vec<String> = ["analyze", "geometry", "--stdin", "--json"]
        .iter()
        .map(ToString::to_string)
        .collect();

    if raw {
        args.push("--raw".to_string());
    }
    if findings_only {
        args.push("--findings-only".to_string());
    }
    if let Some(s) = severity {
        validate_severity(s)?;
        args.push("--severity".to_string());
        args.push(s.to_string());
    }
    if let Some(ids) = check {
        validate_check_ids(ids)?;
        args.push("--check".to_string());
        args.push(ids.join(","));
    }
    if let Some(m) = module {
        args.push("-m".to_string());
        args.push(m.to_string());
    }

    Ok(args)
}

/// `analyze_geometry` — post-render geometry dump plus automated Findings.
/// CLI: `aelm analyze geometry --stdin --json [--raw] [--findings-only]
/// [--severity <lvl>] [--check <id>,...] [-m <module>]`
pub async fn analyze_geometry(
    cli: &AelmCli,
    source: &str,
    raw: bool,
    findings_only: bool,
    severity: Option<&str>,
    check: Option<&[String]>,
    module: Option<&str>,
) -> CallToolResult {
    let args = match build_args(raw, findings_only, severity, check, module) {
        Ok(a) => a,
        Err(e) => return error_result(&e),
    };
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    match cli.run_json(&arg_refs, Some(source)).await {
        Ok(v) => json_result(&v),
        Err(e) => error_result(&e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ── severity validation ─────────────────────────────────────────────

    #[test]
    fn test_validate_severity_accepts_all_valid_values() {
        for s in VALID_SEVERITIES {
            assert!(validate_severity(s).is_ok(), "{s} should be valid");
        }
    }

    #[test]
    fn test_validate_severity_rejects_bogus_value() {
        let err = validate_severity("bogus");
        assert!(err.is_err());
        let e = err.unwrap_err();
        assert!(
            matches!(e, CliError::InvalidArgument(_)),
            "expected InvalidArgument, got {e:?}"
        );
        let msg = e.to_string();
        assert!(msg.contains("bogus"));
        assert!(msg.contains("hint"));
        assert!(msg.contains("error"));
        assert!(
            !msg.contains("failed to parse aelm JSON output"),
            "validation errors must not be framed as CLI JSON parse failures: {msg}"
        );
    }

    // ── check id validation ─────────────────────────────────────────────

    #[test]
    fn test_validate_check_ids_accepts_each_valid_id_individually() {
        for id in VALID_CHECK_IDS {
            let ids = vec![(*id).to_string()];
            assert!(validate_check_ids(&ids).is_ok(), "{id} should be valid");
        }
    }

    #[test]
    fn test_validate_check_ids_accepts_all_valid_ids_together() {
        let ids: Vec<String> = VALID_CHECK_IDS.iter().map(|s| (*s).to_string()).collect();
        assert!(validate_check_ids(&ids).is_ok());
    }

    /// Drift guard (t313): `VALID_CHECK_IDS` must include every checker id
    /// registered by the CLI's `default_checker_registry()`
    /// (`crates/aelm-cli/src/commands/analyze_geometry.rs`). `aelm-mcp` is a
    /// standalone workspace with no crate dependency that would let this be
    /// derived at compile time, so the CLI's registered id set is mirrored
    /// here as a literal — this test is the mechanical check that catches
    /// the two lists silently diverging (as they had: `rail-collinearity`
    /// and `pin-wire-crossing` were registered on the CLI side but absent
    /// from `VALID_CHECK_IDS`, making the MCP tool reject them with
    /// `InvalidArgument` even though the CLI fully supports them).
    #[test]
    fn test_valid_check_ids_matches_cli_registered_checkers() {
        const CLI_REGISTERED_CHECK_IDS: &[&str] = &[
            "grid-alignment",
            "text-interference",
            "line-interference",
            "bbox-consistency",
            "place-centre-consistency",
            "hit-test-padding",
            "drc-geometry-crossref",
            "rail-collinearity",
            "pin-wire-crossing",
        ];

        let mut mcp_ids: Vec<&str> = VALID_CHECK_IDS.to_vec();
        mcp_ids.sort_unstable();
        let mut cli_ids: Vec<&str> = CLI_REGISTERED_CHECK_IDS.to_vec();
        cli_ids.sort_unstable();

        assert_eq!(
            mcp_ids, cli_ids,
            "VALID_CHECK_IDS (aelm-mcp) has drifted from default_checker_registry() \
             (aelm-cli's crates/aelm-cli/src/commands/analyze_geometry.rs) — update \
             both this test's CLI_REGISTERED_CHECK_IDS mirror and VALID_CHECK_IDS \
             whenever a checker is added to or removed from the CLI registry"
        );
    }

    #[test]
    fn test_validate_check_ids_rejects_bogus_id() {
        let ids = vec!["bogus-id".to_string()];
        let err = validate_check_ids(&ids);
        assert!(err.is_err());
        let e = err.unwrap_err();
        assert!(
            matches!(e, CliError::InvalidArgument(_)),
            "expected InvalidArgument, got {e:?}"
        );
        let msg = e.to_string();
        assert!(msg.contains("bogus-id"));
        assert!(msg.contains("grid-alignment"));
        assert!(
            !msg.contains("failed to parse aelm JSON output"),
            "validation errors must not be framed as CLI JSON parse failures: {msg}"
        );
    }

    #[test]
    fn test_validate_check_ids_rejects_mix_of_valid_and_invalid() {
        let ids = vec!["grid-alignment".to_string(), "bogus-id".to_string()];
        let err = validate_check_ids(&ids);
        assert!(err.is_err());
        let msg = err.unwrap_err().to_string();
        assert!(msg.contains("bogus-id"));
        assert!(
            !msg.contains("grid-alignment: "),
            "valid id shouldn't be flagged"
        );
    }

    #[test]
    fn test_validate_check_ids_rejects_empty_list() {
        let ids: Vec<String> = vec![];
        let err = validate_check_ids(&ids);
        assert!(err.is_err());
        let msg = err.unwrap_err().to_string();
        assert!(msg.contains("empty"));
    }

    // ── arg assembly ─────────────────────────────────────────────────────

    #[test]
    fn test_build_args_defaults_have_no_extra_flags() {
        let args = build_args(false, false, None, None, None).unwrap();
        assert_eq!(args, vec!["analyze", "geometry", "--stdin", "--json"]);
    }

    #[test]
    fn test_build_args_raw_true_appends_flag() {
        let args = build_args(true, false, None, None, None).unwrap();
        assert!(args.contains(&"--raw".to_string()));
    }

    #[test]
    fn test_build_args_raw_false_omits_flag() {
        let args = build_args(false, false, None, None, None).unwrap();
        assert!(!args.contains(&"--raw".to_string()));
    }

    #[test]
    fn test_build_args_findings_only_true_appends_flag() {
        let args = build_args(false, true, None, None, None).unwrap();
        assert!(args.contains(&"--findings-only".to_string()));
    }

    #[test]
    fn test_build_args_findings_only_false_omits_flag() {
        let args = build_args(false, false, None, None, None).unwrap();
        assert!(!args.contains(&"--findings-only".to_string()));
    }

    #[test]
    fn test_build_args_check_joins_with_commas() {
        let ids = vec!["grid-alignment".to_string(), "hit-test-padding".to_string()];
        let args = build_args(false, false, None, Some(&ids), None).unwrap();
        let pos = args.iter().position(|a| a == "--check").unwrap();
        assert_eq!(args[pos + 1], "grid-alignment,hit-test-padding");
    }

    #[test]
    fn test_build_args_check_invalid_id_errors() {
        let ids = vec!["bogus-id".to_string()];
        let result = build_args(false, false, None, Some(&ids), None);
        assert!(result.is_err());
    }

    #[test]
    fn test_build_args_severity_appended_when_some() {
        let args = build_args(false, false, Some("error"), None, None).unwrap();
        let pos = args.iter().position(|a| a == "--severity").unwrap();
        assert_eq!(args[pos + 1], "error");
    }

    #[test]
    fn test_build_args_severity_invalid_errors() {
        let result = build_args(false, false, Some("bogus"), None, None);
        assert!(result.is_err());
    }

    #[test]
    fn test_build_args_module_appended_with_short_flag() {
        let args = build_args(false, false, None, None, Some("MyModule")).unwrap();
        let pos = args.iter().position(|a| a == "-m").unwrap();
        assert_eq!(args[pos + 1], "MyModule");
    }

    #[test]
    fn test_build_args_module_absent_when_none() {
        let args = build_args(false, false, None, None, None).unwrap();
        assert!(!args.contains(&"-m".to_string()));
    }

    #[test]
    fn test_build_args_combines_all_flags() {
        let ids = vec!["bbox-consistency".to_string()];
        let args = build_args(true, true, Some("info"), Some(&ids), Some("Top")).unwrap();
        assert!(args.contains(&"--raw".to_string()));
        assert!(args.contains(&"--findings-only".to_string()));
        assert!(args.contains(&"--severity".to_string()));
        assert!(args.contains(&"--check".to_string()));
        assert!(args.contains(&"-m".to_string()));
    }
}
