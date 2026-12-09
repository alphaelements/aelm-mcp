//! The aelm-mcp server: tool router + `ServerHandler` (resources).

use rmcp::handler::server::router::prompt::PromptRouter;
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{
    CallToolResult, GetPromptRequestParams, GetPromptResult, Implementation, ListPromptsResult,
    ListResourcesResult, PaginatedRequestParams, PromptMessage, ProtocolVersion,
    ReadResourceRequestParams, ReadResourceResult, ServerCapabilities, ServerInfo,
};
use rmcp::service::RequestContext;
use rmcp::{
    prompt, prompt_handler, prompt_router, tool, tool_handler, tool_router, ErrorData, RoleServer,
    ServerHandler,
};
use serde::Deserialize;

use crate::cli_runner::AelmCli;
use crate::tools::generate::ScaffoldPart;
use crate::{prompts, resources, tools};

/// Shared server state: the configured CLI runner.
#[derive(Clone)]
pub struct AelmMcpServer {
    cli: AelmCli,
    tool_router: ToolRouter<Self>,
    prompt_router: PromptRouter<Self>,
}

// ── Tool parameter structs ──────────────────────────────────────────────────

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SourceArgs {
    /// Aelm circuit source (`.aelm` text).
    pub source: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct RenderArgs {
    /// Aelm circuit source (`.aelm` text).
    pub source: String,
    /// Theme: `light` (default) or `dark`.
    #[serde(default)]
    pub theme: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct RenderSvgArgs {
    /// Aelm circuit source (`.aelm` text).
    pub source: String,
    /// `.astyle` stylesheet text applied to the render, e.g. domain colors
    /// for a `block_diagram`. Omit to render with the default style.
    #[serde(default)]
    pub astyle_source: Option<String>,
    /// Theme: `light` (default) or `dark`.
    #[serde(default)]
    pub theme: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct RenderPngArgs {
    /// Aelm circuit source (`.aelm` text).
    pub source: String,
    /// `.astyle` stylesheet text applied to the render, e.g. domain colors
    /// for a `block_diagram`. Omit to render with the default style.
    #[serde(default)]
    pub astyle_source: Option<String>,
    /// PNG resolution in DPI (default 150).
    #[serde(default)]
    pub dpi: Option<u32>,
    /// Theme: `light` (default) or `dark`.
    #[serde(default)]
    pub theme: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SuggestPlacementArgs {
    /// Aelm circuit source (`.aelm` text).
    pub source: String,
    /// Decoupling cluster: distance (grid units) from the target IC's edge
    /// to the capacitor row (default 6.0, BD-Layout.md §14.2
    /// `DEFAULT_CLUSTER_OFFSET`).
    #[serde(default)]
    pub cluster_offset: Option<f64>,
    /// Decoupling cluster: pitch (grid units) between adjacent capacitors
    /// in the row (default 3.0, §14.2 `DEFAULT_CLUSTER_PITCH`).
    #[serde(default)]
    pub cluster_pitch: Option<f64>,
    /// Decoupling cluster: distance (grid units) from the target IC pin to
    /// the shared `bind` tap (default 10.0, §14.2 `DEFAULT_TAP_OFFSET`).
    #[serde(default)]
    pub tap_offset: Option<f64>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct NameArgs {
    /// The part / symbol / example name.
    pub name: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SymbolInfoArgs {
    /// Symbol template name (e.g. `resistor`, `ic`).
    pub name: String,
    /// Optional parameters for parametric templates (e.g. `[{"name":"left","value":4}]`).
    #[serde(default)]
    pub params: Vec<ParamPair>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ParamPair {
    /// Parameter name (e.g. `left`, `right`, `pins`).
    pub name: String,
    /// Parameter value (unsigned integer).
    pub value: u32,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SuggestSymbolArgs {
    /// Pin specs as `NAME:ROLE` (e.g. `["G:gate","D:drain","S:source"]`).
    pub pins: Vec<String>,
    /// Optional free-text hint matched against template name/kind.
    #[serde(default)]
    pub kind_hint: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct CategoryArgs {
    /// Optional category filter.
    #[serde(default)]
    pub category: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SearchArgs {
    /// Search query.
    pub query: String,
    /// Maximum number of results (default 20).
    #[serde(default)]
    pub limit: Option<u32>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct PartInfoArgs {
    /// Part name.
    pub name: String,
    /// Include an inline SVG rendering of the part's symbol.
    #[serde(default)]
    pub render_symbol: bool,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ExampleGetArgs {
    /// Example name.
    pub name: String,
    /// Include a rendered SVG of the example.
    #[serde(default)]
    pub render: bool,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct DocArgs {
    /// Topic key. Whole documents: `dsl`, `cli`, `style`, `patterns`, `drc`,
    /// `mistakes`. DSL sub-sections: `dsl/<section>` (e.g. `dsl/timing`,
    /// `dsl/module`, `dsl/block-diagram`). Multiple sections: `dsl/a+b`
    /// (e.g. `dsl/module+connections`). List sections: `dsl/sections`.
    #[serde(default)]
    pub topic: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct AnalyzeArgs {
    /// Aelm circuit source (`.aelm` text).
    pub source: String,
    /// Restrict analysis to a single module by name.
    #[serde(default)]
    pub module: Option<String>,
}

/// Arguments for `export_drilldown`. The drill-down depth limit is a fixed
/// constant of the exporter, so unknown fields (e.g. `max_depth`) are rejected.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DrilldownArgs {
    /// Path to the top-level `.aelm` file of a hierarchical block diagram. Module
    /// references are resolved against files next to it, so a path is required
    /// (source text cannot be used).
    pub path: String,
    /// Root module name (default: first module of the file).
    #[serde(default)]
    pub module: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct GeometryArgs {
    /// Aelm circuit source (`.aelm` text).
    pub source: String,
    /// Include the raw geometry dump (shapes/texts/pins). Large payload (~3.3x) — opt-in for
    /// interference deep-dives only.
    #[serde(default)]
    pub raw: bool,
    /// Drop `interactive_items` for a lean, findings-first payload.
    #[serde(default)]
    pub findings_only: bool,
    /// Minimum severity: `hint` | `info` | `warning` | `error` (default `warning`).
    #[serde(default)]
    pub severity: Option<String>,
    /// Restrict to specific checkers by id. Invalid ids are rejected. Valid: grid-alignment,
    /// text-interference, line-interference, bbox-consistency, place-centre-consistency,
    /// hit-test-padding, drc-geometry-crossref
    #[serde(default)]
    pub check: Option<Vec<String>>,
    /// Restrict analysis to a single module by name (default: first module).
    #[serde(default)]
    pub module: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct MoveArgs {
    /// Aelm circuit source (`.aelm` text).
    pub source: String,
    /// Instance name (e.g. `R1`).
    pub instance: String,
    /// Target X in mm (grid-snapped by the CLI).
    pub x: f64,
    /// Target Y in mm (grid-snapped by the CLI).
    pub y: f64,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct RotateArgs {
    /// Aelm circuit source (`.aelm` text).
    pub source: String,
    /// Instance name.
    pub instance: String,
    /// Rotation in degrees.
    pub degrees: i64,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct MirrorArgs {
    /// Aelm circuit source (`.aelm` text).
    pub source: String,
    /// Instance name.
    pub instance: String,
    /// Mirror axis: `x` or `y`.
    pub axis: String,
}

/// Field display properties for `set_field_display` (`t255` §3.1/§7.2).
/// Every property is optional — omitted properties are left untouched on
/// the target field's existing `fields {}` entry (N-03: this single tool
/// covers visibility-only changes too, via `{ "visible": true }`).
#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct FieldDisplayPropsArgs {
    /// Show/hide the field.
    #[serde(default)]
    pub visible: Option<bool>,
    /// Grid-unit `(dx, dy)` offset from the symbol origin.
    #[serde(default)]
    pub offset: Option<(f64, f64)>,
    /// Text anchor: `left`, `middle`, `right`, `left_top`, `middle_top`,
    /// `right_top`, `left_bottom`, `middle_bottom`, `right_bottom`.
    #[serde(default)]
    pub anchor: Option<String>,
    /// Vertical text anchor override: `top`, `middle`, `baseline`, `bottom`.
    #[serde(default)]
    pub v_anchor: Option<String>,
    /// Font size in mm.
    #[serde(default)]
    pub font_size: Option<f64>,
    /// Font weight: `normal` or `bold`.
    #[serde(default)]
    pub font_weight: Option<String>,
    /// Text rotation in degrees.
    #[serde(default)]
    pub rotation: Option<f64>,
    /// Text color, e.g. `#cc0000`.
    #[serde(default)]
    pub color: Option<String>,
    /// Display-format string with `${field_id}` placeholders.
    #[serde(default)]
    pub format: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SetFieldDisplayArgs {
    /// Aelm circuit source (`.aelm` text).
    pub source: String,
    /// Instance name (e.g. `R1`).
    pub instance: String,
    /// Field ID (`designator`, `value`, `type_name`, a custom metadata
    /// key, ...).
    pub field: String,
    /// Properties to set on the field's `fields {}` entry.
    pub props: FieldDisplayPropsArgs,
    /// Replace `props.offset` with the best collision-avoiding candidate the
    /// `suggest_field_placement` search finds, instead of writing the given
    /// offset verbatim (BD-FieldDisplay §9.3). Defaults to `false`; omitting
    /// it reproduces the pre-§9.3 behavior exactly.
    #[serde(default)]
    pub auto_avoid_collision: Option<bool>,
}

/// `suggest_field_placement` arguments. Mirrors [`SetFieldDisplayArgs`]'s
/// first three fields exactly (`source`/`instance`/`field`) so an agent can
/// chain suggest -> set without reshaping its arguments.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SuggestFieldPlacementArgs {
    /// Aelm circuit source (`.aelm` text).
    pub source: String,
    /// Instance name (e.g. `R1`).
    pub instance: String,
    /// Field ID (`mpn`, `rating`, `value`, ...).
    pub field: String,
    /// How many top-ranked candidates to return (default 3). Controls the
    /// returned count only — the search range is fixed, so raising this does
    /// not slow the search down.
    #[serde(default)]
    pub candidates: Option<u32>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ConnectionArgs {
    /// Aelm circuit source (`.aelm` text).
    pub source: String,
    /// Source pin (e.g. `R1.p2`).
    pub from_pin: String,
    /// Destination pin (e.g. `C1.p1`).
    pub to_pin: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct CreateGroupArgs {
    /// Aelm circuit source (`.aelm` text).
    pub source: String,
    /// Current `.astyle` stylesheet text, if any (e.g. carried forward from
    /// a previous `apply_create_group`/`apply_ungroup` response's
    /// `data.astyle_source`). Omit to start from an empty stylesheet.
    #[serde(default)]
    pub astyle_source: Option<String>,
    /// Member ids: any mix of instance / block / net-tap names.
    pub member_ids: Vec<String>,
    /// New group name (must not collide with an existing group).
    pub name: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct UngroupArgs {
    /// Aelm circuit source (`.aelm` text).
    pub source: String,
    /// Current `.astyle` stylesheet text containing the group to remove
    /// (typically the `data.astyle_source` from the call that created it).
    #[serde(default)]
    pub astyle_source: Option<String>,
    /// Group name to remove.
    pub group_name: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct PromoteGroupArgs {
    /// Aelm circuit source (`.aelm` text).
    pub source: String,
    /// Current `.astyle` stylesheet text containing the group to promote
    /// (typically the `data.astyle_source` from the call that created it).
    #[serde(default)]
    pub astyle_source: Option<String>,
    /// Group name to promote to a `block(shape: none)` instance.
    pub group_name: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ScaffoldArgs {
    /// Module name for the generated skeleton.
    pub module: String,
    /// Instances to scaffold, as `{ name, type_name }` objects.
    pub parts: Vec<ScaffoldPartArg>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ScaffoldPartArg {
    /// Instance name (e.g. `R1`).
    pub name: String,
    /// Part type (e.g. `Resistor`).
    pub type_name: String,
}

// ── Prompt parameter structs ────────────────────────────────────────────────

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct DesignArgs {
    /// What to design (requirements in natural language).
    pub description: String,
    /// Optional constraints (budget, size, voltage, …).
    #[serde(default)]
    pub constraints: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SourceArg {
    /// Aelm circuit source (`.aelm` text).
    pub source: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct DebugArgs {
    /// Aelm circuit source (`.aelm` text).
    pub source: String,
    /// Optional comma-separated DRC codes to focus on.
    #[serde(default)]
    pub error_codes: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct RequirementsArg {
    /// Design requirements for part selection.
    pub requirements: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct LevelArg {
    /// Tutorial level: `beginner`, `intermediate`, or `advanced`.
    pub level: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct GoalArg {
    /// The design goal to iterate toward.
    pub goal: String,
}

// ── Phase 3 parameter structs ───────────────────────────────────────────────

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ExtractArgs {
    /// Aelm circuit source (`.aelm` text).
    pub source: String,
    /// Comma-separated instance names to extract (e.g. `R1,R2,C1`).
    pub instances: String,
    /// Restrict to a single module by name.
    #[serde(default)]
    pub module: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct LibraryPathArg {
    /// Path to a `.alib` file or a directory of them.
    pub path: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SvgArg {
    /// SVG artwork to compile into a symbol block.
    pub svg: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct CatalogSearchArgs {
    /// Case-insensitive stable-ID query.
    pub query: String,
    /// Local immutable `index-v1.json` catalog. Read-only tools never fetch it.
    pub catalog: String,
    /// Optional project `.aproj`; its existing lock is displayed only.
    #[serde(default)]
    pub project: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct CatalogInfoArgs {
    /// Stable public part or module ID.
    pub id: String,
    /// Local immutable `index-v1.json` catalog. Read-only tools never fetch it.
    pub catalog: String,
    /// Optional project `.aproj`; its existing lock is displayed only.
    #[serde(default)]
    pub project: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct FetchLibrariesArgs {
    /// Project `.aproj` file to resolve; this operation can write its adjacent lockfile.
    pub project: String,
    /// Local immutable `index-v1.json` catalog used for explicit resolution.
    pub catalog: String,
    /// Optional CLI Git-cache root override.
    #[serde(default)]
    pub cache_dir: Option<String>,
    /// Forbid network access and use already cached immutable objects only.
    #[serde(default)]
    pub offline: bool,
    /// Refuse any resolution that would modify the existing lockfile.
    #[serde(default)]
    pub locked: bool,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ForkModuleArgs {
    /// Stable external module ID or project alias recorded in `aelm.lock`.
    pub module: String,
    /// Project `.aproj` file. The tool adds the fork as a local path library.
    pub project: String,
    /// New PascalCase local module type and library alias.
    pub name: String,
    /// New, empty output directory, resolved relative to the project.
    pub output_dir: String,
    /// Optional CLI Git-cache root override.
    #[serde(default)]
    pub cache_dir: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct InstantiateModuleArgs {
    /// New local instance identifier, for example `DEC1`.
    pub instance: String,
    /// Imported module definition identifier from `get_module` metadata.
    pub definition: String,
    /// Instance X coordinate in grid units.
    pub x: f64,
    /// Instance Y coordinate in grid units.
    pub y: f64,
    /// Optional clockwise rotation in degrees (default 0).
    #[serde(default)]
    pub rotation: Option<i64>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct DiffArgs {
    /// The "before" circuit source.
    pub before: String,
    /// The "after" circuit source.
    pub after: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct BatchArgs {
    /// Circuit sources to render concurrently.
    pub sources: Vec<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct QueryArg {
    /// Search query (e.g. `voltage divider`, `low-pass filter`).
    pub query: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SimilarArgs {
    /// The reference circuit source.
    pub source: String,
    /// Candidate circuit sources to compare against.
    pub candidates: Vec<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct PcbSyncStatusArgs {
    /// `.apcb` board source text.
    pub apcb: String,
    /// Schematic `.aelm` source text the board is compared against.
    pub aelm: String,
    /// Optional `.afp` footprint source texts (repeat for multiple files).
    #[serde(default)]
    pub afp: Vec<String>,
    /// PCB scope (`pcb: "<name>"` in the schematic) this board realises.
    /// Restricts the board to that scope's instances. Omit to use the whole
    /// module.
    #[serde(default)]
    pub scope: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ListFootprintsArgs {
    /// `.afp` footprint source texts (repeat for multiple files). Omit to
    /// resolve via the default search order (`.aproj footprint_libraries {}`
    /// / stdlib).
    #[serde(default)]
    pub afp: Vec<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct FootprintInfoArgs {
    /// Footprint name (`FootprintDef.name`, e.g. `"0603"`, `"SOIC-8"`).
    pub name: String,
    /// `.afp` footprint source texts (repeat for multiple files).
    #[serde(default)]
    pub afp: Vec<String>,
}

/// Shared PCB input arguments for `pcb_check` / `pcb_export_svg` /
/// `pcb_route` (t363.8.1, M1).
///
/// `apcb_source` is required — it is the `.apcb` board every one of these
/// tools operates on. `aproj_source` is an optional scope-resolution aid:
/// when supplied, its `pcb_bindings{}`/`sheets{}` entries must reference the
/// fixed temp-file names these tools always write to (`"board.apcb"` for
/// the board, `"schematic.aelm"` for `aelm_source`), and resolution goes
/// through the `.aproj` reverse lookup instead of an explicit `--aelm`
/// override. When `aproj_source`'s `pcb_bindings{}` has more than one entry
/// matching `"board.apcb"` and no `scope` is given, resolution errors
/// (`E_PROJ_004`) rather than silently picking one.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PcbCheckArgs {
    /// `.apcb` board source text.
    pub apcb_source: String,
    /// Optional `.aproj` project source text for `pcb_bindings{}` scope
    /// resolution (see this struct's own doc comment for the naming
    /// contract this relies on).
    #[serde(default)]
    pub aproj_source: Option<String>,
    /// PCB scope (`pcb_bindings{}` entry name) overriding the reverse
    /// lookup. Required when `aproj_source` declares more than one
    /// `pcb_bindings{}` entry for this board.
    #[serde(default)]
    pub scope: Option<String>,
    /// Optional `.afp` footprint source texts (repeat for multiple files).
    #[serde(default)]
    pub afp: Vec<String>,
    /// Optional schematic `.aelm` source text for net-aware PCB DRC.
    #[serde(default)]
    pub aelm_source: Option<String>,
    /// Optional `.astyle` stylesheet source text (zone/DRC/net-class
    /// cascade).
    #[serde(default)]
    pub astyle_source: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PcbExportSvgArgs {
    /// `.apcb` board source text.
    pub apcb_source: String,
    /// Optional `.aproj` project source text for `pcb_bindings{}` scope
    /// resolution (see [`PcbCheckArgs`]'s doc comment for the naming
    /// contract).
    #[serde(default)]
    pub aproj_source: Option<String>,
    /// PCB scope (`pcb_bindings{}` entry name) overriding the reverse
    /// lookup.
    #[serde(default)]
    pub scope: Option<String>,
    /// Optional `.afp` footprint source texts (repeat for multiple files).
    #[serde(default)]
    pub afp: Vec<String>,
    /// Optional schematic `.aelm` source text (enables ratsnest and
    /// net-aware autoroute).
    #[serde(default)]
    pub aelm_source: Option<String>,
    /// Optional `.astyle` stylesheet source text driving zone-fill /
    /// net-class settings.
    #[serde(default)]
    pub astyle_source: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PcbRouteArgs {
    /// `.apcb` board source text.
    pub apcb_source: String,
    /// Optional `.aproj` project source text for `pcb_bindings{}` scope
    /// resolution (see [`PcbCheckArgs`]'s doc comment for the naming
    /// contract).
    #[serde(default)]
    pub aproj_source: Option<String>,
    /// PCB scope (`pcb_bindings{}` entry name) overriding the reverse
    /// lookup.
    #[serde(default)]
    pub scope: Option<String>,
    /// Optional `.afp` footprint source texts (repeat for multiple files).
    #[serde(default)]
    pub afp: Vec<String>,
    /// Optional schematic `.aelm` source text (enables net-aware autoroute
    /// and ratsnest-derived endpoints).
    #[serde(default)]
    pub aelm_source: Option<String>,
    /// Optional `.astyle` stylesheet source text driving net-class trace
    /// widths / clearances.
    #[serde(default)]
    pub astyle_source: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PcbGetLayoutArgs {
    /// `.apcb` board source text.
    pub apcb_source: String,
    /// Optional `.aproj` project source text for `pcb_bindings{}` scope
    /// resolution (see [`PcbCheckArgs`]'s doc comment for the naming
    /// contract).
    #[serde(default)]
    pub aproj_source: Option<String>,
    /// PCB scope (`pcb_bindings{}` entry name) overriding the reverse
    /// lookup.
    #[serde(default)]
    pub scope: Option<String>,
    /// Optional `.afp` footprint source texts (repeat for multiple files).
    #[serde(default)]
    pub afp: Vec<String>,
    /// Optional schematic `.aelm` source text (enables net-aware autoroute
    /// and ratsnest-derived endpoints).
    #[serde(default)]
    pub aelm_source: Option<String>,
    /// Optional `.astyle` stylesheet source text driving net-class trace
    /// widths / clearances.
    #[serde(default)]
    pub astyle_source: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PcbExtractCplArgs {
    /// `.apcb` board source text.
    pub apcb_source: String,
    /// Optional `.aproj` project source text for `pcb_bindings{}` scope
    /// resolution (see [`PcbCheckArgs`]'s doc comment for the naming
    /// contract).
    #[serde(default)]
    pub aproj_source: Option<String>,
    /// PCB scope (`pcb_bindings{}` entry name) overriding the reverse
    /// lookup.
    #[serde(default)]
    pub scope: Option<String>,
    /// Optional `.afp` footprint source texts (repeat for multiple files).
    #[serde(default)]
    pub afp: Vec<String>,
    /// Optional schematic `.aelm` source text.
    #[serde(default)]
    pub aelm_source: Option<String>,
    /// Optional `.astyle` stylesheet source text.
    #[serde(default)]
    pub astyle_source: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PcbApplyMoveArgs {
    /// `.aelm` schematic source text to rewrite. PCB placement is owned by
    /// the schematic (`#239`/SPEC-02) — this tool never touches a `.apcb`
    /// board source.
    pub aelm_source: String,
    /// Footprint designator to move (e.g. `"R1"`).
    pub designator: String,
    /// Footprint's current absolute board X (mm) — needed to shift a
    /// relative `pcb_place:` offset by the move delta.
    pub old_x: f64,
    /// Footprint's current absolute board Y (mm).
    pub old_y: f64,
    /// New absolute board X (mm).
    pub x: f64,
    /// New absolute board Y (mm).
    pub y: f64,
}

/// `aelm pcb apply-waypoint`'s edit operation, mirroring the CLI's
/// `PcbWaypointOp` value enum.
#[derive(Debug, Clone, Copy, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PcbWaypointOpArg {
    Move,
    Insert,
    Delete,
}

impl PcbWaypointOpArg {
    fn as_cli_str(self) -> &'static str {
        match self {
            Self::Move => "move",
            Self::Insert => "insert",
            Self::Delete => "delete",
        }
    }
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PcbApplyWaypointArgs {
    /// `.apcb` board source text to rewrite.
    pub apcb_source: String,
    /// Trace net name.
    pub net: String,
    /// Trace copper layer (e.g. `"F.Cu"`).
    pub layer: String,
    /// Waypoint edit: `move` (rewrite `index`'s coordinates), `insert` (add a
    /// new `x`/`y` waypoint before `index`, or append when `index` equals the
    /// trace's current waypoint count), or `delete` (remove `index`, ignoring
    /// `x`/`y`).
    pub op: PcbWaypointOpArg,
    /// 0-based waypoint index (source order).
    pub index: usize,
    /// New/inserted waypoint X (mm). Ignored by `delete`.
    #[serde(default)]
    pub x: f64,
    /// New/inserted waypoint Y (mm). Ignored by `delete`.
    #[serde(default)]
    pub y: f64,
    /// Which `trace <net> <layer>` occurrence to edit (0-based, source order)
    /// when two or more traces share the same net + layer.
    #[serde(default)]
    pub trace_ordinal: usize,
}

// ── Tool router ─────────────────────────────────────────────────────────────

#[tool_router]
impl AelmMcpServer {
    pub fn new(cli: AelmCli) -> Self {
        Self {
            cli,
            tool_router: Self::tool_router(),
            prompt_router: Self::prompt_router(),
        }
    }

    #[tool(
        description = "Parse Aelm circuit source into structured IR (modules, parts, connections)."
    )]
    async fn parse(&self, Parameters(a): Parameters<SourceArgs>) -> CallToolResult {
        tools::parse::parse(&self.cli, &a.source).await
    }

    #[tool(
        description = "Validate a circuit: parse plus DRC checks. Returns diagnostics with severity and source spans."
    )]
    async fn validate(&self, Parameters(a): Parameters<SourceArgs>) -> CallToolResult {
        tools::parse::validate(&self.cli, &a.source).await
    }

    #[tool(description = "Format Aelm source code and return the formatted text.")]
    async fn format(&self, Parameters(a): Parameters<SourceArgs>) -> CallToolResult {
        tools::parse::format(&self.cli, &a.source).await
    }

    #[tool(
        description = "Render a circuit to an SVG image (returns SVG text and an inline image). Pass astyle_source to apply a .astyle stylesheet (e.g. domain colors on a block_diagram, which is monochrome by default)."
    )]
    async fn render_svg(&self, Parameters(a): Parameters<RenderSvgArgs>) -> CallToolResult {
        tools::render::render_svg(
            &self.cli,
            &a.source,
            a.astyle_source.as_deref(),
            a.theme.as_deref(),
        )
        .await
    }

    #[tool(
        description = "Render a circuit to a PNG image (returns an inline image). Pass astyle_source to apply a .astyle stylesheet (e.g. domain colors on a block_diagram, which is monochrome by default)."
    )]
    async fn render_png(&self, Parameters(a): Parameters<RenderPngArgs>) -> CallToolResult {
        tools::render::render_png(
            &self.cli,
            &a.source,
            a.astyle_source.as_deref(),
            a.dpi,
            a.theme.as_deref(),
        )
        .await
    }

    #[tool(
        description = "Render a single symbol template to SVG by name (e.g. `resistor`, `op_amp`)."
    )]
    async fn render_symbol(&self, Parameters(a): Parameters<NameArgs>) -> CallToolResult {
        tools::render::render_symbol(&self.cli, &a.name).await
    }

    #[tool(description = "List parts from the standard library and any configured user libraries.")]
    async fn list_parts(&self, Parameters(a): Parameters<CategoryArgs>) -> CallToolResult {
        tools::parts::list_parts(&self.cli, a.category.as_deref()).await
    }

    #[tool(description = "Fuzzy-search parts by name, description, or category.")]
    async fn search_parts(&self, Parameters(a): Parameters<SearchArgs>) -> CallToolResult {
        tools::parts::search_parts(&self.cli, &a.query, a.limit).await
    }

    #[tool(
        description = "Get detailed information about a part, optionally with an inline symbol SVG."
    )]
    async fn get_part_info(&self, Parameters(a): Parameters<PartInfoArgs>) -> CallToolResult {
        tools::parts::get_part_info(&self.cli, &a.name, a.render_symbol).await
    }

    #[tool(description = "List built-in and user-defined symbol templates.")]
    async fn list_symbols(&self, Parameters(a): Parameters<CategoryArgs>) -> CallToolResult {
        tools::symbols::list_symbols(&self.cli, a.category.as_deref()).await
    }

    #[tool(
        description = "Get detailed information about a symbol template (pins, bounds, metadata). Pass params for parametric templates like ic(left:4, right:4)."
    )]
    async fn get_symbol_info(&self, Parameters(a): Parameters<SymbolInfoArgs>) -> CallToolResult {
        let params: Vec<(String, u32)> =
            a.params.iter().map(|p| (p.name.clone(), p.value)).collect();
        tools::symbols::get_symbol_info(&self.cli, &a.name, &params).await
    }

    #[tool(
        description = "Suggest builtin symbol templates matching a pin configuration. Returns ranked candidates with scores."
    )]
    async fn suggest_symbol_template(
        &self,
        Parameters(a): Parameters<SuggestSymbolArgs>,
    ) -> CallToolResult {
        tools::symbols::suggest_symbol_template(&self.cli, &a.pins, a.kind_hint.as_deref()).await
    }

    #[tool(description = "List bundled example circuits.")]
    async fn list_examples(&self, Parameters(a): Parameters<CategoryArgs>) -> CallToolResult {
        tools::examples::list_examples(&self.cli, a.category.as_deref()).await
    }

    #[tool(description = "Get an example circuit's source, optionally with a rendered SVG.")]
    async fn get_example(&self, Parameters(a): Parameters<ExampleGetArgs>) -> CallToolResult {
        tools::examples::get_example(&self.cli, &a.name, a.render).await
    }

    #[tool(
        description = "Get embedded Aelm reference documentation. Topics: dsl, cli, style, patterns, drc, mistakes. DSL sub-sections: dsl/timing, dsl/module, dsl/block-diagram, etc. (dsl/sections lists all). Multi-section: dsl/module+connections."
    )]
    async fn get_dsl_reference(&self, Parameters(a): Parameters<DocArgs>) -> CallToolResult {
        tools::docs::get_reference(a.topic.as_deref())
    }

    // ── Analysis (Phase 2) ──────────────────────────────────────────────

    #[tool(
        description = "Analyze a circuit: per-module instance/connection/net counts, parts used, DRC summary, and a complexity estimate."
    )]
    async fn analyze_project(&self, Parameters(a): Parameters<SourceArgs>) -> CallToolResult {
        tools::project::analyze_project(&self.cli, &a.source).await
    }

    #[tool(
        description = "Extract the net connectivity graph: each net's name, electrical type, and member pins."
    )]
    async fn extract_netlist(&self, Parameters(a): Parameters<AnalyzeArgs>) -> CallToolResult {
        tools::project::extract_netlist(&self.cli, &a.source, a.module.as_deref()).await
    }

    #[tool(
        description = "Generate a bill of materials grouped by part and value, with footprints, reference designators, and procurement metadata (mpn/manufacturer/datasheet) when the part defines a metadata{} block."
    )]
    async fn extract_bom(&self, Parameters(a): Parameters<AnalyzeArgs>) -> CallToolResult {
        tools::project::extract_bom(&self.cli, &a.source, a.module.as_deref()).await
    }

    #[tool(
        description = "Export a hierarchical block diagram as one SVG per module level. Starting from the \
         root module, every module reference is followed (fixed depth limit 16; cycles and unresolved \
         references are reported as diagnostics, not followed). Each parent SVG wraps the blocks of \
         resolved references in an `<a href=\"<Child>.svg\">` link to the child level's file name. \
         Returns `data.levels[]` (module, file, depth, parent, parent_block, svg) in breadth-first \
         order plus `diagnostics` (E_DDN_001 unresolved, E_DDN_002 cycle, E_DDN_003 depth limit)."
    )]
    async fn export_drilldown(&self, Parameters(a): Parameters<DrilldownArgs>) -> CallToolResult {
        tools::drilldown::export_drilldown(&self.cli, &a.path, a.module.as_deref()).await
    }

    #[tool(
        description = "Post-render geometry debug dump: raw shapes/texts/pins (opt-in via `raw`, ~3.3x \
         payload), `interactive_items` (drop via `findings_only`), and automated `findings` from \
         geometry checkers. Valid `check` ids (case-sensitive, exact match): grid-alignment, \
         text-interference, line-interference, bbox-consistency, place-centre-consistency, \
         hit-test-padding, drc-geometry-crossref. Valid `severity` thresholds (case-sensitive): hint, \
         info, warning, error (default warning). Invalid `check`/`severity` values are rejected before \
         the circuit is analyzed."
    )]
    async fn analyze_geometry(&self, Parameters(a): Parameters<GeometryArgs>) -> CallToolResult {
        tools::geometry::analyze_geometry(
            &self.cli,
            &a.source,
            a.raw,
            a.findings_only,
            a.severity.as_deref(),
            a.check.as_deref(),
            a.module.as_deref(),
        )
        .await
    }

    // ── Edit (Phase 2, dry-run) ─────────────────────────────────────────

    #[tool(
        description = "Move an instance to (x, y). Returns the modified source and a line diff; the input is never mutated."
    )]
    async fn apply_move(&self, Parameters(a): Parameters<MoveArgs>) -> CallToolResult {
        tools::edit::apply_move(&self.cli, &a.source, &a.instance, a.x, a.y).await
    }

    #[tool(description = "Rotate an instance by a number of degrees. Returns modified source.")]
    async fn apply_rotate(&self, Parameters(a): Parameters<RotateArgs>) -> CallToolResult {
        tools::edit::apply_rotate(&self.cli, &a.source, &a.instance, a.degrees).await
    }

    #[tool(description = "Mirror an instance across the `x` or `y` axis. Returns modified source.")]
    async fn apply_mirror(&self, Parameters(a): Parameters<MirrorArgs>) -> CallToolResult {
        tools::edit::apply_mirror(&self.cli, &a.source, &a.instance, &a.axis).await
    }

    #[tool(description = "Add a connection between two pins. Returns modified source.")]
    async fn apply_add_connection(
        &self,
        Parameters(a): Parameters<ConnectionArgs>,
    ) -> CallToolResult {
        tools::edit::apply_add_connection(&self.cli, &a.source, &a.from_pin, &a.to_pin).await
    }

    #[tool(
        description = "Set field display properties (visible, offset, anchor, font, color, format) on one instance's `fields {}` entry. This is the sole entry point for field visibility too — pass `{ \"visible\": true }` in `props`. Set `auto_avoid_collision: true` to replace `props.offset` with the best collision-avoiding candidate (default false). Returns modified source."
    )]
    async fn set_field_display(
        &self,
        Parameters(a): Parameters<SetFieldDisplayArgs>,
    ) -> CallToolResult {
        tools::edit::set_field_display(
            &self.cli,
            &a.source,
            &a.instance,
            &a.field,
            a.props.visible,
            a.props.offset,
            a.props.anchor.as_deref(),
            a.props.v_anchor.as_deref(),
            a.props.font_size,
            a.props.font_weight.as_deref(),
            a.props.rotation,
            a.props.color.as_deref(),
            a.props.format.as_deref(),
            a.auto_avoid_collision.unwrap_or(false),
        )
        .await
    }

    #[tool(
        description = "Suggest collision-avoiding `offset` candidates for one instance field label, ranked best-first (fewest conflicts, then nearest to the current position). Read-only. Each candidate carries `{offset, anchor, conflict_count, conflicts}`; `offset` is in grid units and can be passed straight to `set_field_display`'s `props.offset`. `outcome` always states what the search found, including when no collision-free placement exists."
    )]
    async fn suggest_field_placement(
        &self,
        Parameters(a): Parameters<SuggestFieldPlacementArgs>,
    ) -> CallToolResult {
        tools::fields::suggest_field_placement(
            &self.cli,
            &a.source,
            &a.instance,
            &a.field,
            a.candidates,
        )
        .await
    }

    #[tool(description = "Delete a connection between two pins. Returns modified source.")]
    async fn apply_delete_connection(
        &self,
        Parameters(a): Parameters<ConnectionArgs>,
    ) -> CallToolResult {
        tools::edit::apply_delete_connection(&self.cli, &a.source, &a.from_pin, &a.to_pin).await
    }

    #[tool(
        description = "Build a new .astyle group from member_ids (any mix of instance/block/net-tap names). Metadata-only edit: never touches .aelm, never triggers a pipeline re-layout. Pass the current astyle_source (e.g. from a prior call's data.astyle_source) to compose with existing groups; omitted, it starts from an empty stylesheet. Returns the modified .astyle source as data.astyle_source."
    )]
    async fn apply_create_group(
        &self,
        Parameters(a): Parameters<CreateGroupArgs>,
    ) -> CallToolResult {
        tools::edit::apply_create_group(
            &self.cli,
            &a.source,
            a.astyle_source.as_deref(),
            &a.member_ids,
            &a.name,
        )
        .await
    }

    #[tool(
        description = "Remove a named group from .astyle. Metadata-only edit: never touches .aelm. Pass the astyle_source containing the group to remove (e.g. from the apply_create_group call that built it) — without it there is no group to find. Returns the modified .astyle source as data.astyle_source."
    )]
    async fn apply_ungroup(&self, Parameters(a): Parameters<UngroupArgs>) -> CallToolResult {
        tools::edit::apply_ungroup(
            &self.cli,
            &a.source,
            a.astyle_source.as_deref(),
            &a.group_name,
        )
        .await
    }

    #[tool(
        description = "Promote a named .astyle group to a block(shape: none) instance (one-way, explicit-only — never an implicit side effect of grouping). Rewrites every member's place: from module-world to block-local grid coordinates in .aelm, appends the new block declaration, and removes the group's entry from .astyle. Never rewires ConnectionDefs crossing the new block boundary — inspect data.affected_connections and confirm with the user before calling this if you care about that. Pass the astyle_source containing the group to promote (e.g. from the apply_create_group call that built it). Returns the modified sources as data.aelm_source / data.astyle_source and the affected connections as data.affected_connections."
    )]
    async fn apply_promote_group(
        &self,
        Parameters(a): Parameters<PromoteGroupArgs>,
    ) -> CallToolResult {
        tools::edit::apply_promote_group(
            &self.cli,
            &a.source,
            a.astyle_source.as_deref(),
            &a.group_name,
        )
        .await
    }

    // ── Generation (Phase 2) ────────────────────────────────────────────

    #[tool(
        description = "Generate a valid .aelm skeleton from a module name and a list of parts, then validate it."
    )]
    async fn scaffold_circuit(&self, Parameters(a): Parameters<ScaffoldArgs>) -> CallToolResult {
        let parts: Vec<ScaffoldPart> = a
            .parts
            .into_iter()
            .map(|p| ScaffoldPart {
                name: p.name,
                type_name: p.type_name,
            })
            .collect();
        tools::generate::scaffold_circuit(&self.cli, &a.module, &parts).await
    }

    // ── Advanced analysis (Phase 3) ─────────────────────────────────────

    #[tool(description = "Topological analysis: isolated instances and per-net fan-out.")]
    async fn analyze_connectivity(&self, Parameters(a): Parameters<AnalyzeArgs>) -> CallToolResult {
        tools::project::analyze_connectivity(&self.cli, &a.source, a.module.as_deref()).await
    }

    #[tool(
        description = "Extract a set of instances and their mutual connections into a standalone module."
    )]
    async fn extract_subcircuit(&self, Parameters(a): Parameters<ExtractArgs>) -> CallToolResult {
        tools::project::extract_subcircuit(&self.cli, &a.source, &a.instances, a.module.as_deref())
            .await
    }

    #[tool(
        description = "Structural diff between two circuit versions (added/removed/changed instances)."
    )]
    async fn diff_circuits(&self, Parameters(a): Parameters<DiffArgs>) -> CallToolResult {
        tools::advanced::diff_circuits(&self.cli, &a.before, &a.after).await
    }

    #[tool(description = "Render multiple circuits to SVG concurrently.")]
    async fn render_batch(&self, Parameters(a): Parameters<BatchArgs>) -> CallToolResult {
        tools::advanced::render_batch(&self.cli, &a.sources).await
    }

    #[tool(description = "Render a circuit two ways (light vs dark) for visual comparison.")]
    async fn preview_style(&self, Parameters(a): Parameters<RenderArgs>) -> CallToolResult {
        tools::advanced::preview_style(&self.cli, &a.source, a.theme.as_deref()).await
    }

    #[tool(
        description = "Suggest placement: list instances missing an explicit place: hint, and \
                        propose decoupling-capacitor cluster layouts (BD-Layout.md §14)."
    )]
    async fn suggest_placement(
        &self,
        Parameters(a): Parameters<SuggestPlacementArgs>,
    ) -> CallToolResult {
        tools::advanced::suggest_placement(
            &self.cli,
            &a.source,
            a.cluster_offset,
            a.cluster_pitch,
            a.tap_offset,
        )
        .await
    }

    #[tool(
        description = "Evaluate calc/plot expressions by rendering the circuit and returning the data."
    )]
    async fn evaluate_calc(&self, Parameters(a): Parameters<SourceArgs>) -> CallToolResult {
        tools::advanced::evaluate_calc(&self.cli, &a.source).await
    }

    #[tool(description = "Suggest a circuit pattern from the embedded pattern library by query.")]
    async fn suggest_circuit_pattern(&self, Parameters(a): Parameters<QueryArg>) -> CallToolResult {
        tools::advanced::suggest_circuit_pattern(&a.query)
    }

    #[tool(description = "Rank candidate circuits by topological similarity to a reference.")]
    async fn find_similar_circuits(
        &self,
        Parameters(a): Parameters<SimilarArgs>,
    ) -> CallToolResult {
        tools::advanced::find_similar_circuits(&self.cli, &a.source, &a.candidates).await
    }

    // ── Library (Phase 3) ───────────────────────────────────────────────

    #[tool(description = "Validate a .alib library file or directory.")]
    async fn validate_library(&self, Parameters(a): Parameters<LibraryPathArg>) -> CallToolResult {
        tools::library::validate_library(&self.cli, &a.path).await
    }

    #[tool(description = "Compile SVG artwork into an Aelm symbol block.")]
    async fn compile_svg_to_symbol(&self, Parameters(a): Parameters<SvgArg>) -> CallToolResult {
        tools::library::compile_svg_to_symbol(&self.cli, &a.svg).await
    }

    #[tool(
        description = "Suggest pin placement candidates for SVG artwork without <aelm:pin> elements. Returns a JSON report listing vertices and edge midpoints with recommended pin directions."
    )]
    async fn suggest_symbol_pins(&self, Parameters(a): Parameters<SvgArg>) -> CallToolResult {
        tools::library::suggest_symbol_pins(&self.cli, &a.svg).await
    }

    #[tool(
        description = "Search a local public part catalog by stable ID. Read-only: no network access and no file writes."
    )]
    async fn search_libraries(
        &self,
        Parameters(a): Parameters<CatalogSearchArgs>,
    ) -> CallToolResult {
        tools::library::search_libraries(&self.cli, &a.query, &a.catalog, a.project.as_deref())
            .await
    }

    #[tool(
        description = "Get immutable version, locator, and dependency metadata for a local public part catalog entry. Read-only: no network access and no file writes."
    )]
    async fn get_library_info(&self, Parameters(a): Parameters<CatalogInfoArgs>) -> CallToolResult {
        tools::library::get_library_info(&self.cli, &a.id, &a.catalog, a.project.as_deref()).await
    }

    #[tool(
        description = "Explicitly resolve a project against a catalog and hydrate its immutable library cache. This can write aelm.lock/cache and may use the network unless offline is true."
    )]
    async fn fetch_libraries(
        &self,
        Parameters(a): Parameters<FetchLibrariesArgs>,
    ) -> CallToolResult {
        tools::library::fetch_libraries(
            &self.cli,
            &a.project,
            &a.catalog,
            a.cache_dir.as_deref(),
            a.offline,
            a.locked,
        )
        .await
    }

    #[tool(
        description = "Fork an immutable external module into an editable project-local library. Writes the output directory and updates the project .aproj; refuses collisions and non-empty outputs."
    )]
    async fn fork_module(&self, Parameters(a): Parameters<ForkModuleArgs>) -> CallToolResult {
        tools::library::fork_module(
            &self.cli,
            &a.module,
            &a.project,
            &a.name,
            &a.output_dir,
            a.cache_dir.as_deref(),
        )
        .await
    }

    #[tool(
        description = "Search a local public routed-module catalog by stable ID. Read-only: no network access and no file writes."
    )]
    async fn search_modules(&self, Parameters(a): Parameters<CatalogSearchArgs>) -> CallToolResult {
        tools::library::search_modules(&self.cli, &a.query, &a.catalog, a.project.as_deref()).await
    }

    #[tool(
        description = "Get immutable version, locator, definition, and dependency metadata for a local public routed-module catalog entry. Read-only: no network access and no file writes."
    )]
    async fn get_module(&self, Parameters(a): Parameters<CatalogInfoArgs>) -> CallToolResult {
        tools::library::get_module(&self.cli, &a.id, &a.catalog, a.project.as_deref()).await
    }

    #[tool(
        description = "Generate a placement-ready module instance source line. Does not fetch, modify files, or use the network; import the fetched module definition separately."
    )]
    async fn instantiate_module(
        &self,
        Parameters(a): Parameters<InstantiateModuleArgs>,
    ) -> CallToolResult {
        tools::library::instantiate_module(&a.instance, &a.definition, a.x, a.y, a.rotation)
    }

    #[tool(
        description = "Read-only schematic <-> board synchronization status for a PCB board: added/removed/renamed schematic instances, board copper on an unknown net, and a changed default footprint. Never applies anything — report only."
    )]
    async fn pcb_sync_status(
        &self,
        Parameters(a): Parameters<PcbSyncStatusArgs>,
    ) -> CallToolResult {
        tools::pcb::pcb_sync_status(&self.cli, &a.apcb, &a.aelm, &a.afp, a.scope.as_deref()).await
    }

    #[tool(
        description = "List every PCB footprint resolved via the search order (--afp > .aproj footprint_libraries > stdlib)."
    )]
    async fn list_footprints(
        &self,
        Parameters(a): Parameters<ListFootprintsArgs>,
    ) -> CallToolResult {
        tools::pcb::list_footprints(&self.cli, &a.afp).await
    }

    #[tool(
        description = "Get detailed information about a PCB footprint by name: pads, courtyard bounding box, overall bbox."
    )]
    async fn get_footprint_info(
        &self,
        Parameters(a): Parameters<FootprintInfoArgs>,
    ) -> CallToolResult {
        tools::pcb::get_footprint_info(&self.cli, &a.name, &a.afp).await
    }

    #[tool(
        description = "Render a single PCB footprint (pads + silk + courtyard) to a standalone SVG image."
    )]
    async fn render_footprint(
        &self,
        Parameters(a): Parameters<FootprintInfoArgs>,
    ) -> CallToolResult {
        tools::pcb::render_footprint(&self.cli, &a.name, &a.afp).await
    }

    #[tool(
        description = "Parse and validate a PCB board (.apcb): DRC diagnostics plus board name, footprint count, and trace count."
    )]
    async fn pcb_check(&self, Parameters(a): Parameters<PcbCheckArgs>) -> CallToolResult {
        tools::pcb::pcb_check(
            &self.cli,
            Some(&a.apcb_source),
            a.aproj_source.as_deref(),
            a.scope.as_deref(),
            &a.afp,
            a.aelm_source.as_deref(),
            a.astyle_source.as_deref(),
        )
        .await
    }

    #[tool(
        description = "Render a PCB board (.apcb) to an SVG image via the full Stage1-3 pipeline (identical to what the VS Code PCB editor draws)."
    )]
    async fn pcb_export_svg(&self, Parameters(a): Parameters<PcbExportSvgArgs>) -> CallToolResult {
        tools::pcb::pcb_export_svg(
            &self.cli,
            Some(&a.apcb_source),
            a.aproj_source.as_deref(),
            a.scope.as_deref(),
            &a.afp,
            a.aelm_source.as_deref(),
            a.astyle_source.as_deref(),
        )
        .await
    }

    #[tool(
        description = "Autoroute a PCB board (.apcb) and return each trace's resolved polyline plus unrouted nets."
    )]
    async fn pcb_route(&self, Parameters(a): Parameters<PcbRouteArgs>) -> CallToolResult {
        tools::pcb::pcb_route(
            &self.cli,
            Some(&a.apcb_source),
            a.aproj_source.as_deref(),
            a.scope.as_deref(),
            &a.afp,
            a.aelm_source.as_deref(),
            a.astyle_source.as_deref(),
        )
        .await
    }

    #[tool(
        description = "Dump the full PCB layout artifact as JSON: every placed footprint (with world-space pads), every resolved trace polyline, every via, and the board's bounding box."
    )]
    async fn pcb_get_layout(&self, Parameters(a): Parameters<PcbGetLayoutArgs>) -> CallToolResult {
        tools::pcb::pcb_get_layout(
            &self.cli,
            Some(&a.apcb_source),
            a.aproj_source.as_deref(),
            a.scope.as_deref(),
            &a.afp,
            a.aelm_source.as_deref(),
            a.astyle_source.as_deref(),
        )
        .await
    }

    #[tool(
        description = "Export a CPL (component placement list) CSV for pick-and-place from a PCB board: designator,footprint,x,y,side,rotation, sorted by designator."
    )]
    async fn pcb_extract_cpl(
        &self,
        Parameters(a): Parameters<PcbExtractCplArgs>,
    ) -> CallToolResult {
        tools::pcb::pcb_extract_cpl(
            &self.cli,
            Some(&a.apcb_source),
            a.aproj_source.as_deref(),
            a.scope.as_deref(),
            &a.afp,
            a.aelm_source.as_deref(),
            a.astyle_source.as_deref(),
        )
        .await
    }

    #[tool(
        description = "Move a PCB footprint by rewriting its pcb_place: hint in the .aelm schematic source. PCB placement is owned by the schematic, not the board (.apcb has no placement syntax) — this tool never touches a .apcb source. Returns the rewritten .aelm; the input is never mutated."
    )]
    async fn pcb_apply_move(&self, Parameters(a): Parameters<PcbApplyMoveArgs>) -> CallToolResult {
        tools::pcb::pcb_apply_move(
            &self.cli,
            &a.aelm_source,
            &a.designator,
            a.old_x,
            a.old_y,
            a.x,
            a.y,
        )
        .await
    }

    #[tool(
        description = "Move, insert, or delete one via (x, y) waypoint of a guided trace in a PCB board (.apcb) source. Traces remain .apcb-owned (only placement moved to .aelm). trace_ordinal disambiguates which trace <net> <layer> occurrence to edit when two or more traces share the same net + layer."
    )]
    async fn pcb_apply_waypoint(
        &self,
        Parameters(a): Parameters<PcbApplyWaypointArgs>,
    ) -> CallToolResult {
        tools::pcb::pcb_apply_waypoint(
            &self.cli,
            &a.apcb_source,
            &a.net,
            &a.layer,
            a.op.as_cli_str(),
            a.index,
            a.x,
            a.y,
            a.trace_ordinal,
        )
        .await
    }
}

// ── Prompt router ───────────────────────────────────────────────────────────

#[prompt_router]
impl AelmMcpServer {
    #[prompt(
        name = "design_circuit",
        description = "Guide the design of a circuit from requirements to valid Aelm source."
    )]
    async fn design_circuit(&self, Parameters(a): Parameters<DesignArgs>) -> Vec<PromptMessage> {
        prompts::design_circuit(&a.description, a.constraints.as_deref())
    }

    #[prompt(
        name = "review_circuit",
        description = "Review an existing circuit for DRC issues, mistakes, and improvements."
    )]
    async fn review_circuit(&self, Parameters(a): Parameters<SourceArg>) -> Vec<PromptMessage> {
        prompts::review_circuit(&a.source)
    }

    #[prompt(
        name = "debug_drc",
        description = "Diagnose and fix DRC errors in a circuit, optionally focused on specific codes."
    )]
    async fn debug_drc(&self, Parameters(a): Parameters<DebugArgs>) -> Vec<PromptMessage> {
        prompts::debug_drc(&a.source, a.error_codes.as_deref())
    }

    #[prompt(
        name = "select_parts",
        description = "Recommend parts for a design requirement, grounded in the catalog."
    )]
    async fn select_parts(&self, Parameters(a): Parameters<RequirementsArg>) -> Vec<PromptMessage> {
        prompts::select_parts(&a.requirements)
    }

    #[prompt(
        name = "learn_aelm",
        description = "Structured Aelm tutorial at beginner, intermediate, or advanced level."
    )]
    async fn learn_aelm(&self, Parameters(a): Parameters<LevelArg>) -> Vec<PromptMessage> {
        prompts::learn_aelm(&a.level)
    }

    #[prompt(
        name = "explain_circuit",
        description = "Explain how a circuit works, step by step."
    )]
    async fn explain_circuit(&self, Parameters(a): Parameters<SourceArg>) -> Vec<PromptMessage> {
        prompts::explain_circuit(&a.source)
    }

    #[prompt(
        name = "interactive_design",
        description = "Iterative render → validate → refine design loop toward a goal."
    )]
    async fn interactive_design(&self, Parameters(a): Parameters<GoalArg>) -> Vec<PromptMessage> {
        prompts::interactive_design(&a.goal)
    }
}

// ── Server handler (info + resources) ───────────────────────────────────────

#[tool_handler(router = self.tool_router)]
#[prompt_handler(router = self.prompt_router)]
impl ServerHandler for AelmMcpServer {
    fn get_info(&self) -> ServerInfo {
        // ServerInfo is #[non_exhaustive]; build from Default and overwrite.
        let mut info = ServerInfo::default();
        info.protocol_version = ProtocolVersion::LATEST;
        info.capabilities = ServerCapabilities::builder()
            .enable_tools()
            .enable_resources()
            .enable_prompts()
            .build();
        info.server_info = Implementation::from_build_env();
        info.instructions = Some(
            "Aelm MCP server: design, validate, render, and analyze text-based electronic \
             circuits. Use `get_dsl_reference` first to learn the DSL, `list_parts` / \
             `list_symbols` to discover the library, and `validate` / `render_svg` to check \
             your work."
                .to_string(),
        );
        info
    }

    async fn list_resources(
        &self,
        _request: Option<rmcp::model::PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, ErrorData> {
        Ok(ListResourcesResult::with_all_items(resources::docs::list()))
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResult, ErrorData> {
        match resources::docs::read(&request.uri) {
            Some(contents) => Ok(ReadResourceResult::new(vec![contents])),
            None => Err(ErrorData::resource_not_found(
                format!("unknown resource: {}", request.uri),
                None,
            )),
        }
    }
}
