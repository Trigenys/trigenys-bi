//! v0.13 Rodada 2 (Frente F): extraído de `dax/mod.rs` (só MOVE) —
//! `DaxTableData` (tabela carregada em memória) e a inferência de tipo
//! de coluna (`infer_column_type`/`refine_declared_number_type`).
use super::{value::is_iso_date_like, ColumnType, DaxValue};
use serde_json::Value as JsonValue;
use std::collections::HashMap;

#[derive(Debug, Clone)]
pub struct DaxTableData {
    pub name: String,
    pub columns: Vec<String>,
    pub col_index: HashMap<String, usize>,
    pub col_types: Vec<ColumnType>,
    pub rows: Vec<Vec<DaxValue>>,
    /// Map of lowercased column name -> sortByColumn name (e.g. "mês" -> "MêsNum").
    pub sort_by_columns: HashMap<String, String>,
    /// True for a materialized calculated table (CALENDAR, CALENDARAUTO,
    /// SUMMARIZE, ADDCOLUMNS, UNION, ..., or a TMDL `calculated` partition).
    /// CALENDARAUTO must skip these when scanning `model.tables` for date
    /// columns (dax.guide/calendarauto: "CALENDARAUTO ignores calculated
    /// tables and calculated columns"). Defaults to `false`; synthetic
    /// query-time tables (VALUES/FILTER/... intermediate results) are never
    /// calculated *model* tables, so they also default to `false`.
    pub is_calculated: bool,
}

impl DaxTableData {
    pub fn from_json_rows(name: &str, columns: Vec<String>, raw_rows: &[serde_json::Map<String, JsonValue>]) -> Self {
        Self::from_json_rows_typed(name, columns, raw_rows, &[])
    }

    /// Builds table data, honoring per-column declared types where given
    /// (`declared_types[i]` aligned with `columns[i]`, `None`/out-of-range
    /// means "infer"). When a column has no declared type, infers one from
    /// its values: all-integral numbers -> Integer, ISO date-shaped strings
    /// -> Date, otherwise falls back to per-cell inference (`DaxValue::from_json`).
    pub fn from_json_rows_typed(
        name: &str,
        columns: Vec<String>,
        raw_rows: &[serde_json::Map<String, JsonValue>],
        declared_types: &[Option<String>],
    ) -> Self {
        let mut col_index = HashMap::new();
        for (idx, c) in columns.iter().enumerate() {
            col_index.insert(c.to_lowercase(), idx);
        }
        let col_types: Vec<ColumnType> = columns
            .iter()
            .enumerate()
            .map(|(idx, c)| {
                let declared = declared_types.get(idx).and_then(|o| o.as_deref());
                ColumnType::from_str_opt(declared)
                    .map(|ct| refine_declared_number_type(ct, declared, c, raw_rows))
                    .unwrap_or_else(|| infer_column_type(c, raw_rows))
            })
            .collect();
        let rows = raw_rows
            .iter()
            .map(|rmap| {
                columns
                    .iter()
                    .enumerate()
                    .map(|(idx, c)| {
                        rmap.get(c)
                            .map(|v| DaxValue::from_json_as(v, Some(col_types[idx])))
                            .unwrap_or(DaxValue::Blank)
                    })
                    .collect()
            })
            .collect();
        Self {
            name: name.to_string(),
            columns,
            col_index,
            col_types,
            rows,
            sort_by_columns: HashMap::new(),
            is_calculated: false,
        }
    }

    pub fn get_col_idx(&self, col_name: &str) -> Option<usize> {
        self.col_index.get(&col_name.to_lowercase()).copied()
    }

    pub fn sort_by_col_idx(&self, col_idx: usize) -> Option<usize> {
        let col_name = self.columns.get(col_idx)?;
        let sb_name = self.sort_by_columns.get(&col_name.to_lowercase())?;
        self.get_col_idx(sb_name)
    }
}

/// `'number'` is ambiguous between Integer/Decimal in the frontend's type
/// vocabulary; refine it from the column's own data the same way inference
/// would, so an explicitly-declared `number` column with only integral
/// values still ends up `Integer` (matters for `+`/`-` promotion and
/// `to_json` shape).
fn refine_declared_number_type(
    declared: ColumnType,
    raw: Option<&str>,
    col_name: &str,
    raw_rows: &[serde_json::Map<String, JsonValue>],
) -> ColumnType {
    if raw != Some("number") || declared != ColumnType::Decimal {
        return declared;
    }
    let mut all_integral = true;
    let mut any = false;
    for r in raw_rows {
        if let Some(JsonValue::Number(n)) = r.get(col_name) {
            any = true;
            if n.as_f64().map(|f| f.fract() != 0.0).unwrap_or(true) {
                all_integral = false;
                break;
            }
        }
    }
    if any && all_integral {
        ColumnType::Integer
    } else {
        ColumnType::Decimal
    }
}

fn infer_column_type(col_name: &str, raw_rows: &[serde_json::Map<String, JsonValue>]) -> ColumnType {
    let mut saw_number = false;
    let mut saw_string = false;
    let mut saw_other = false;
    let mut all_integral = true;
    let mut all_iso_date = true;
    for r in raw_rows {
        match r.get(col_name) {
            None | Some(JsonValue::Null) => {}
            Some(JsonValue::Number(n)) => {
                saw_number = true;
                if n.as_f64().map(|f| f.fract() != 0.0).unwrap_or(true) {
                    all_integral = false;
                }
            }
            Some(JsonValue::String(s)) => {
                saw_string = true;
                if !is_iso_date_like(s) {
                    all_iso_date = false;
                }
            }
            _ => saw_other = true,
        }
    }
    if saw_number && !saw_string && !saw_other {
        if all_integral {
            ColumnType::Integer
        } else {
            ColumnType::Decimal
        }
    } else if saw_string && !saw_number && !saw_other && all_iso_date {
        ColumnType::Date
    } else {
        ColumnType::Text // per-cell DaxValue::from_json still infers Integer/Decimal/Date individually
    }
}
