//! Field placement tools — thin wrap of `aelm fields suggest`
//! (BD-FieldDisplay §9.2).
//!
//! `aelm fields suggest` reads a file path (it has no `--stdin`), so the
//! incoming source is written to a private temp file, similar to the
//! `apply_*` tools in [`super::edit`]. Unlike those, no `--dry-run` is needed:
//! the subcommand is read-only by construction. It gets its **own** temp
//! *directory* rather than a bare temp file, because unlike `fields set` it
//! runs the full parse -> layout -> render pipeline, which resolves a sibling
//! `.aproj`: a stray project file left in the system temp dir by any other
//! process would otherwise be picked up as this source's project.

use rmcp::model::CallToolResult;
use tempfile::Builder;

use crate::cli_runner::AelmCli;
use crate::error::CliError;

use super::{error_result, json_result};

/// Highest `candidates` value accepted. The search range is fixed at 8
/// directions x 3 distances plus the baseline, so no ranking can ever be
/// longer than this and a larger request is a caller mistake worth naming
/// rather than silently clamping.
const MAX_CANDIDATES: u32 = 25;

/// Validate the requested candidate count before invoking the CLI, so a
/// caller gets a self-correcting message instead of a raw clap usage dump.
fn validate_candidates(candidates: Option<u32>) -> Result<Option<u32>, CliError> {
    match candidates {
        None => Ok(None),
        Some(0) => Err(CliError::InvalidArgument(
            "`candidates` must be at least 1; omit the field for the default (3)".to_string(),
        )),
        Some(n) if n > MAX_CANDIDATES => Err(CliError::InvalidArgument(format!(
            "`candidates` must be at most {MAX_CANDIDATES} (the search evaluates \
             8 directions x 3 distances plus the baseline); got {n}"
        ))),
        Some(n) => Ok(Some(n)),
    }
}

/// `suggest_field_placement` — ranked collision-avoiding `offset` candidates
/// for one instance field label. CLI: `aelm fields suggest <file> <instance>
/// <field> [--candidates N] --json`.
pub async fn suggest_field_placement(
    cli: &AelmCli,
    source: &str,
    instance: &str,
    field: &str,
    candidates: Option<u32>,
) -> CallToolResult {
    let candidates = match validate_candidates(candidates) {
        Ok(c) => c,
        Err(e) => return error_result(&e),
    };

    let dir = match Builder::new().prefix("aelm-fields-suggest-").tempdir() {
        Ok(d) => d,
        Err(e) => return error_result(&CliError::Io(e)),
    };
    let file_path = dir.path().join("input.aelm");
    if let Err(e) = std::fs::write(&file_path, source) {
        return error_result(&CliError::Io(e));
    }
    let path = file_path.to_string_lossy().into_owned();

    let count = candidates.map(|n| n.to_string());
    let mut args: Vec<&str> = vec!["fields", "suggest", &path, instance, field];
    if let Some(n) = count.as_deref() {
        args.push("--candidates");
        args.push(n);
    }
    args.push("--json");

    match cli.run_json(&args, None).await {
        Ok(v) => json_result(&v),
        Err(e) => error_result(&e),
    }
    // `dir` drops here, removing the temp directory and the source in it.
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_validate_candidates_none_is_accepted() {
        assert!(matches!(validate_candidates(None), Ok(None)));
    }

    #[test]
    fn test_validate_candidates_accepts_in_range_values() {
        for n in [1, 3, MAX_CANDIDATES] {
            assert!(
                matches!(validate_candidates(Some(n)), Ok(Some(v)) if v == n),
                "{n} should be accepted"
            );
        }
    }

    #[test]
    fn test_validate_candidates_rejects_zero_with_a_named_message() {
        let err = validate_candidates(Some(0)).expect_err("0 must be rejected");
        assert!(matches!(err, CliError::InvalidArgument(_)));
        let msg = err.to_string();
        assert!(msg.contains("candidates"), "{msg}");
        assert!(msg.contains('3'), "the default must be stated: {msg}");
    }

    #[test]
    fn test_validate_candidates_rejects_above_the_search_range() {
        let err =
            validate_candidates(Some(MAX_CANDIDATES + 1)).expect_err("over-range must be rejected");
        let msg = err.to_string();
        assert!(msg.contains(&MAX_CANDIDATES.to_string()), "{msg}");
        assert!(
            !msg.contains("failed to parse aelm JSON output"),
            "validation errors must not be framed as CLI JSON parse failures: {msg}"
        );
    }
}
