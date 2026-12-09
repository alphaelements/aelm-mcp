//! Embedded reference documentation served as a tool and as MCP resources.
//!
//! The markdown files under `docs/` are compiled into the binary so the server
//! is self-contained — no runtime file lookups, works regardless of where the
//! `aelm-mcp` binary is installed.
//!
//! ## Section routing
//!
//! `topic: "dsl/timing"` returns only the timing-chart section of the DSL
//! reference instead of all 2 000+ lines. This keeps the AI context window
//! small when only one DSL area is needed.

use rmcp::model::{CallToolResult, Content};

/// One embedded reference document.
pub struct DocTopic {
    /// Stable topic key used in `aelm://docs/{topic}` and the tool's `topic` arg.
    pub key: &'static str,
    /// Human-readable title.
    pub title: &'static str,
    /// Full markdown body.
    pub body: &'static str,
}

/// All embedded topics. Order is the listing order.
pub const TOPICS: &[DocTopic] = &[
    DocTopic {
        key: "dsl",
        title: "DSL Reference",
        body: include_str!("../../docs/dsl-reference.md"),
    },
    DocTopic {
        key: "cli",
        title: "CLI Reference",
        body: include_str!("../../docs/cli-reference.md"),
    },
    DocTopic {
        key: "style",
        title: "Style Reference",
        body: include_str!("../../docs/style-reference.md"),
    },
    DocTopic {
        key: "patterns",
        title: "Circuit Patterns",
        body: include_str!("../../docs/circuit-patterns.md"),
    },
    DocTopic {
        key: "drc",
        title: "DRC Rules",
        body: include_str!("../../docs/drc-rules.md"),
    },
    DocTopic {
        key: "mistakes",
        title: "Common Mistakes",
        body: include_str!("../../docs/common-mistakes.md"),
    },
];

/// Maps a section key to a heading prefix in the DSL reference.
///
/// The extractor finds the first `## ` line whose text (after `## `) starts
/// with the prefix, and collects all lines until the next `## ` heading.
struct DslSection {
    key: &'static str,
    heading_prefix: &'static str,
}

const DSL_SECTIONS: &[DslSection] = &[
    DslSection {
        key: "overview",
        heading_prefix: "§1 Overview",
    },
    DslSection {
        key: "file-structure",
        heading_prefix: "§2 File Structure",
    },
    DslSection {
        key: "part",
        heading_prefix: "§3 Part Definition",
    },
    DslSection {
        key: "module",
        heading_prefix: "§4 Module Definition",
    },
    DslSection {
        key: "placement",
        heading_prefix: "§5 Placement Hints",
    },
    DslSection {
        key: "symbols",
        heading_prefix: "§5.5 Custom Symbols",
    },
    DslSection {
        key: "block-diagram",
        heading_prefix: "§5.6 Block-Diagram",
    },
    DslSection {
        key: "groups",
        heading_prefix: "§5.7 Groups",
    },
    DslSection {
        key: "timing",
        heading_prefix: "§5.8 Timing Charts",
    },
    DslSection {
        key: "stdlib",
        heading_prefix: "§6 Standard Library",
    },
    DslSection {
        key: "transistors",
        heading_prefix: "§7 Transistor Pin",
    },
    DslSection {
        key: "drafting",
        heading_prefix: "§8 Drafting Rules",
    },
    DslSection {
        key: "drc",
        heading_prefix: "§8.5 DRC Rule",
    },
    DslSection {
        key: "patterns",
        heading_prefix: "§9 Typical Circuit",
    },
    DslSection {
        key: "mistakes",
        heading_prefix: "§10 Common Mistakes",
    },
];

/// Look up a topic by key.
pub fn topic(key: &str) -> Option<&'static DocTopic> {
    TOPICS.iter().find(|t| t.key == key)
}

/// Comma-separated list of valid topic keys (for error messages).
pub fn topic_keys() -> String {
    TOPICS.iter().map(|t| t.key).collect::<Vec<_>>().join(", ")
}

/// List available section keys for a topic. Returns `None` if the topic has
/// no sections or is unknown. Currently only `dsl` has sections.
pub fn section_keys(topic_key: &str) -> Option<Vec<&'static str>> {
    if topic_key == "dsl" {
        Some(DSL_SECTIONS.iter().map(|s| s.key).collect())
    } else {
        None
    }
}

/// Extract a single `## ` section from a markdown document.
///
/// Finds the first `## ` line whose remainder starts with `heading_prefix`,
/// then collects that line plus all following lines until the next `## ` line
/// (exclusive) or EOF.
fn extract_section(body: &str, heading_prefix: &str) -> Option<String> {
    let mut capturing = false;
    let mut result = Vec::new();

    for line in body.lines() {
        if capturing {
            if line.starts_with("## ") {
                break;
            }
            result.push(line);
        } else if let Some(after) = line.strip_prefix("## ") {
            if after.starts_with(heading_prefix) {
                capturing = true;
                result.push(line);
            }
        }
    }

    if result.is_empty() {
        None
    } else {
        Some(result.join("\n"))
    }
}

/// Extract multiple sections and join them with a separator.
pub fn extract_sections(body: &str, section_keys_list: &[&str]) -> Option<String> {
    let mut parts = Vec::new();
    for key in section_keys_list {
        if let Some(sec) = DSL_SECTIONS.iter().find(|s| s.key == *key) {
            if let Some(text) = extract_section(body, sec.heading_prefix) {
                parts.push(text);
            }
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("\n\n---\n\n"))
    }
}

/// `get_dsl_reference` — return an embedded reference document by topic.
///
/// Accepts:
/// - `None` or `"dsl"` → full DSL reference
/// - `"dsl/<section>"` → specific section of DSL reference (e.g. `"dsl/timing"`)
/// - `"dsl/sections"` → list available section keys
/// - `"cli"`, `"style"`, `"patterns"`, `"drc"`, `"mistakes"` → full topic doc
pub fn get_reference(requested: Option<&str>) -> CallToolResult {
    match requested {
        None | Some("dsl") => deliver("dsl"),
        Some("dsl/sections") => {
            let keys: Vec<&str> = DSL_SECTIONS.iter().map(|s| s.key).collect();
            CallToolResult::success(vec![Content::text(format!(
                "Available DSL sections (use as topic: \"dsl/<section>\"):\n{}",
                keys.join(", ")
            ))])
        }
        Some(key) if key.starts_with("dsl/") => {
            let section = &key[4..];
            let Some(dsl_topic) = topic("dsl") else {
                return CallToolResult::error(vec![Content::text(
                    "internal error: dsl topic not found".to_string(),
                )]);
            };
            let dsl_body = dsl_topic.body;

            if section.contains('+') {
                let keys: Vec<&str> = section.split('+').collect();
                match extract_sections(dsl_body, &keys) {
                    Some(text) => CallToolResult::success(vec![Content::text(text)]),
                    None => CallToolResult::error(vec![Content::text(format!(
                        "no matching sections found for '{key}'. Use topic: \"dsl/sections\" to list available sections."
                    ))]),
                }
            } else {
                match DSL_SECTIONS.iter().find(|s| s.key == section) {
                    Some(sec) => match extract_section(dsl_body, sec.heading_prefix) {
                        Some(text) => CallToolResult::success(vec![Content::text(text)]),
                        None => CallToolResult::error(vec![Content::text(format!(
                            "section '{section}' heading not found in DSL reference."
                        ))]),
                    },
                    None => CallToolResult::error(vec![Content::text(format!(
                        "unknown DSL section '{section}'. Use topic: \"dsl/sections\" to list available sections."
                    ))]),
                }
            }
        }
        Some(key) => match topic(key) {
            Some(_) => deliver(key),
            None => CallToolResult::error(vec![Content::text(format!(
                "unknown doc topic '{key}'. Available: {}, or dsl/<section> for DSL sub-sections.",
                topic_keys()
            ))]),
        },
    }
}

fn deliver(key: &str) -> CallToolResult {
    topic(key).map_or_else(
        || CallToolResult::error(vec![Content::text(format!("unknown doc topic '{key}'"))]),
        |t| CallToolResult::success(vec![Content::text(t.body.to_string())]),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_all_topics_have_nonempty_bodies() {
        for t in TOPICS {
            assert!(!t.body.is_empty(), "topic {} must have a body", t.key);
            assert!(!t.title.is_empty());
        }
    }

    #[test]
    fn test_topic_lookup_known() {
        assert!(topic("dsl").is_some());
        assert!(topic("cli").is_some());
        assert!(topic("patterns").is_some());
    }

    #[test]
    fn test_topic_lookup_unknown() {
        assert!(topic("nonexistent").is_none());
    }

    #[test]
    fn test_topic_keys_lists_all() {
        let keys = topic_keys();
        assert!(keys.contains("dsl"));
        assert!(keys.contains("mistakes"));
    }

    #[test]
    fn test_get_reference_defaults_to_dsl() {
        let r = get_reference(None);
        assert_eq!(r.is_error, Some(false));
    }

    #[test]
    fn test_get_reference_unknown_topic_is_error() {
        let r = get_reference(Some("bogus"));
        assert_eq!(r.is_error, Some(true));
    }

    #[test]
    fn test_get_reference_known_topic() {
        let r = get_reference(Some("drc"));
        assert_eq!(r.is_error, Some(false));
    }

    // ── Section routing tests ──────────────────────────────────────────

    #[test]
    fn test_section_routing_timing() {
        let r = get_reference(Some("dsl/timing"));
        assert_eq!(r.is_error, Some(false));
        let text = extract_text(&r);
        assert!(
            text.contains("Timing Charts"),
            "must contain timing heading"
        );
        assert!(
            !text.contains("§1 Overview"),
            "must not contain other sections"
        );
    }

    #[test]
    fn test_section_routing_overview() {
        let r = get_reference(Some("dsl/overview"));
        assert_eq!(r.is_error, Some(false));
        let text = extract_text(&r);
        assert!(text.contains("Overview"));
    }

    #[test]
    fn test_section_routing_block_diagram() {
        let r = get_reference(Some("dsl/block-diagram"));
        assert_eq!(r.is_error, Some(false));
        let text = extract_text(&r);
        assert!(text.contains("Block-Diagram"));
    }

    #[test]
    fn test_section_routing_unknown_section() {
        let r = get_reference(Some("dsl/nonexistent"));
        assert_eq!(r.is_error, Some(true));
    }

    #[test]
    fn test_section_routing_sections_list() {
        let r = get_reference(Some("dsl/sections"));
        assert_eq!(r.is_error, Some(false));
        let text = extract_text(&r);
        assert!(text.contains("timing"));
        assert!(text.contains("module"));
        assert!(text.contains("block-diagram"));
    }

    #[test]
    fn test_section_routing_multi_section() {
        let r = get_reference(Some("dsl/overview+timing"));
        assert_eq!(r.is_error, Some(false));
        let text = extract_text(&r);
        assert!(text.contains("Overview"), "must contain overview");
        assert!(text.contains("Timing Charts"), "must contain timing");
    }

    #[test]
    fn test_section_routing_backward_compat_dsl() {
        let full = get_reference(Some("dsl"));
        assert_eq!(full.is_error, Some(false));
        let text = extract_text(&full);
        assert!(text.contains("§1 Overview"), "full DSL must contain §1");
        assert!(
            text.contains("§5.8 Timing Charts"),
            "full DSL must contain §5.8"
        );
    }

    #[test]
    fn test_all_dsl_sections_extractable() {
        let dsl_body = topic("dsl").unwrap().body;
        for sec in DSL_SECTIONS {
            let extracted = extract_section(dsl_body, sec.heading_prefix);
            assert!(
                extracted.is_some(),
                "section '{}' (prefix '{}') must be extractable from DSL reference",
                sec.key,
                sec.heading_prefix
            );
            let text = extracted.unwrap();
            assert!(
                text.len() > 10,
                "section '{}' must have non-trivial content, got {} bytes",
                sec.key,
                text.len()
            );
        }
    }

    #[test]
    fn test_section_keys_returns_dsl_sections() {
        let keys = section_keys("dsl");
        assert!(keys.is_some());
        let keys = keys.unwrap();
        assert!(keys.contains(&"timing"));
        assert!(keys.contains(&"module"));
        assert!(keys.contains(&"overview"));
    }

    #[test]
    fn test_section_keys_returns_none_for_non_dsl() {
        assert!(section_keys("cli").is_none());
        assert!(section_keys("unknown").is_none());
    }

    fn extract_text(r: &CallToolResult) -> String {
        r.content
            .iter()
            .filter_map(|c| match c.raw {
                rmcp::model::RawContent::Text(ref t) => Some(t.text.as_str()),
                _ => None,
            })
            .collect::<String>()
    }
}
