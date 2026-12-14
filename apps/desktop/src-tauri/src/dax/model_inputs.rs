//! v0.13 Rodada 2 (Frente F): extraído de `dax/mod.rs` (só MOVE) —
//! structs de INPUT do payload de sync (`DaxModelSyncPayload` e tudo
//! que ela referencia: relacionamentos, grupos de cálculo, roles,
//! medidas, tabelas, UDFs). Re-exportados em `dax::mod`.
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaxRelationshipInput {
    pub from_table: String,
    pub from_column: String,
    pub to_table: String,
    pub to_column: String,
    pub cross_filter_direction: String,
    pub is_active: bool,
    /// Bug #3c (v0.12-D): cardinalidade declarada ("1:N", "N:1", "1:1",
    /// "N:N"). Antes deste campo, a propagação de filtro assumia sempre
    /// `to_table`=lado 1 / `from_table`=lado N, então um relacionamento
    /// real "1:N" (`from_table` é o lado 1) propagava filtro ao contrário
    /// — ver `DaxModel::compute_relationship_cardinality_sides`, que
    /// combina este campo com a unicidade real dos dados (payloads
    /// antigos sem o campo, ou com um valor desatualizado, ainda caem no
    /// caminho certo). `#[serde(default)]` = `"N:1"` (mesmo comportamento
    /// de antes de este campo existir).
    #[serde(default = "default_cardinality")]
    pub cardinality: String,
}

fn default_cardinality() -> String {
    "N:1".to_string()
}

/// v0.12 Frente A2: one `calculationItem` of a TMDL `calculationGroup`
/// (`definition/tables/*.tmdl`). See `pbi::tmdl::parse_table_tmdl` for the
/// TMDL grammar and `docs/V012.md`/`docs/TS_ONLY_INVENTORY.md` §1/§2 for why
/// this exists (the TS-only engine had `functions/calculationGroups.ts`;
/// the Rust engine did not read `calculationGroup` at all before this).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaxCalcItemInput {
    pub name: String,
    pub expression: String,
    #[serde(default)]
    pub ordinal: i32,
    /// TMDL `formatStringDefinition` body (a DAX expression returning text),
    /// read by `SELECTEDMEASUREFORMATSTRING()`. `None` = inherit the
    /// measure's own `formatString`.
    #[serde(default)]
    pub format_string_expression: Option<String>,
}

/// A TMDL `calculationGroup` block attached to one table (the "Calculation
/// Group" dimension). `DaxTableInput::calculation_group` carries this from
/// the frontend sync so the evaluator can substitute `SELECTEDMEASURE()`
/// when a calculation item from this group is the active filter on the
/// group's own column (see `DaxModel::calc_groups`/`evaluator::pick_calc_item`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaxCalcGroupInput {
    #[serde(default)]
    pub precedence: i32,
    pub items: Vec<DaxCalcItemInput>,
}

/// Runtime form of `DaxCalcGroupInput`, with the table/column resolved
/// (`column` is the calc group table's own grouping column — by TMDL
/// convention, the single regular column of that table, e.g. "Name").
#[derive(Debug, Clone)]
pub struct CalcGroupRuntime {
    /// Lowercase table name.
    pub table: String,
    /// Lowercase column name (the one filtered to select a calculation item).
    pub column: String,
    pub precedence: i32,
    pub items: Vec<DaxCalcItemInput>,
}

/// v0.12 Frente A2: one `tablePermission` row inside a TMDL
/// `definition/roles/<Nome>.tmdl` role (`role.rs`/`pbi::tmdl::parse_role_tmdl`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaxRoleTablePermission {
    pub table: String,
    pub filter_expression: String,
}

/// A TMDL RLS role: `modelPermission: read` + one `tablePermission` per
/// restricted table. Several active roles union (OR) their row sets per
/// table (`DaxModel::active_roles`, see `build_filter_context`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaxRoleInput {
    pub name: String,
    #[serde(default)]
    pub model_permission: String,
    pub table_permissions: Vec<DaxRoleTablePermission>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaxMeasureInput {
    pub name: String,
    pub table_name: String,
    pub formula: String,
    /// v0.11 Rodada 2 Frente F (bugfix): TMDL `formatString` for this
    /// measure (or a fallback derived from `Measure.format` on the
    /// frontend when the TMDL file had none), used by the DAX Query
    /// View so a `DEFINE MEASURE`'s new measure can inherit a format
    /// from the real measure it references (see
    /// `query_view::qexec::infer_measure_format`). `None` means no
    /// format info reached Rust for this measure.
    #[serde(default)]
    pub format_string: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaxTableInput {
    pub name: String,
    pub columns: Vec<String>,
    pub rows: Vec<serde_json::Map<String, JsonValue>>,
    /// Per-column data type, aligned by index with `columns`. Optional: a
    /// shorter vec, missing entries (`None`) or the whole field being
    /// absent (old frontend payloads) fall back to type inference. Values:
    /// `"text" | "number" | "date" | "boolean" | "currency" | "percentage"`.
    #[serde(default)]
    pub column_types: Vec<Option<String>>,
    /// When set, this table's data comes from the DuckDB table of this name
    /// (ALL rows, not the frontend's `PREVIEW_ROW_LIMIT`-capped preview).
    /// `rows` is then ignored (the frontend sends `[]`). Tables without a
    /// backing DuckDB table (sample data, manual entry, inline REST, etc.)
    /// keep using `rows`. See `docs/RUST_ENGINE_2.md` §3 step 2.
    #[serde(default)]
    pub duckdb_table: Option<String>,
    /// Optional column name -> sortByColumn name metadata for chronological/custom ordering.
    #[serde(default)]
    pub sort_by_columns: HashMap<String, String>,
    /// True for a calculated table (TMDL `calculated` partition / "Nova
    /// tabela" with a DAX table expression). `rows`/`columns` are ignored;
    /// the table is materialized from `expression` by
    /// `calculated::materialize_calculated_tables`. CALENDARAUTO must skip
    /// these tables when scanning for date columns (dax.guide/calendarauto).
    #[serde(default)]
    pub is_calculated: bool,
    /// DAX table expression for a calculated table (CALENDAR, CALENDARAUTO,
    /// SUMMARIZE, SUMMARIZECOLUMNS, ADDCOLUMNS, UNION, FILTER, DISTINCT,
    /// DATATABLE, ...). Only meaningful when `is_calculated` is true.
    #[serde(default)]
    pub expression: Option<String>,
    /// Calculated columns on this table: lowercased column name -> DAX row
    /// expression (RELATED/RELATEDTABLE/EARLIER in scope). Values for these
    /// columns in `rows` are ignored; they're computed per-row by
    /// `calculated::materialize_calculated_columns`.
    #[serde(default)]
    pub calculated_columns: HashMap<String, String>,
    /// v0.11 Rodada 2 Frente F (DAX Query View bugfix): lowercased column
    /// name -> the model's TMDL `formatString` for that column (e.g.
    /// `dCalendario[Ano]` -> `"0"`). Lets a `SUMMARIZECOLUMNS` group-by
    /// column keep the model's own number format instead of the UI
    /// guessing generic grouping for every numeric cell (see
    /// `query_view::qexec::DaxQueryColumn::format_string`). Absent/unknown
    /// columns simply have no entry — callers must treat a miss as "no
    /// explicit format, fall back to the type default".
    #[serde(default)]
    pub column_format_strings: HashMap<String, String>,
    /// v0.12 Frente A2: TMDL `calculationGroup` block, when this table is a
    /// calculation group dimension (`DaxCalcGroupInput`). `None` for every
    /// ordinary table. See `DaxModel::calc_groups`.
    #[serde(default)]
    pub calculation_group: Option<DaxCalcGroupInput>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaxModelSyncPayload {
    pub tables: Vec<DaxTableInput>,
    pub relationships: Vec<DaxRelationshipInput>,
    pub measures: Vec<DaxMeasureInput>,
    /// v0.13 Frente B: UDF library (`udfManager.ts`), sent on every sync so
    /// the Rust engine can resolve calls like `MinhaUdf(...)` inside
    /// measures/calculated columns/the DAX Query View. `#[serde(default)]`
    /// so an older frontend payload (no UDFs yet) still deserializes.
    #[serde(default)]
    pub functions: Vec<DaxUdfInput>,
}

/// One entry of the UDF library sync payload: raw signature + body text,
/// parsed server-side by `dax::udf::parse_udf_definition` (so the Rust
/// parser is the single source of truth for "is this UDF accepted by the
/// engine", not a duplicated TS parser). A UDF whose text fails to parse
/// (bad signature, body syntax error, name collision with a native
/// function) is simply dropped from `DaxModel::udfs` — the dedicated
/// `validate_udf_definition` Tauri command is what the UI calls to surface
/// the error to the user *before* saving (see `UdfLibraryModal.tsx`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaxUdfInput {
    pub name: String,
    /// Raw parameter-list text, e.g. `"x: SCALAR VAL, t: TABLE"` (no outer
    /// parentheses required, but tolerated).
    pub params: String,
    pub body: String,
}
