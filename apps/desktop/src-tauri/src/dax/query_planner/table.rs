// v0.12 Rodada 3, Frente G: dividido de `query_planner.rs` (refatoracao pura; so moveu codigo).

use super::grouping::{cmp_json_for_sort, collect_groups, eval_field_opt};
use super::{NativeGroupLevel, NativeVisualQueryRequest};
use crate::dax::{build_filter_context, DaxModel, FilterContext, NativeFilterInput};
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use std::collections::HashMap;
use std::time::Instant;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeTableQueryRequest {
    pub table_id: String,
    /// Group-by columns ("resumir" in Power BI). Empty = raw/detail rows
    /// ("não resumir"): one row per underlying fact row.
    #[serde(default)]
    pub group_fields: Vec<String>,
    /// Detail columns shown as-is when `group_fields` is empty.
    #[serde(default)]
    pub raw_fields: Vec<String>,
    /// Measure (or column+aggregation) columns, evaluated in each row's context.
    #[serde(default)]
    pub value_fields: Vec<String>,
    pub aggregation: Option<String>,
    #[serde(default)]
    pub filters: Vec<NativeFilterInput>,
    /// Name of a column in `columns` (below) to sort the full result by,
    /// before Top N / pagination — mirrors the table's `sortByColumn`.
    pub sort_field: Option<String>,
    /// v0.11 Rodada 2, Frente E: mirrors the TS `sortRows({ sortByColumn })` —
    /// when set AND present among `columns` (group/raw/value fields), rows
    /// are ordered by THIS column's values instead of `sort_field`'s own
    /// (e.g. a "Mês" text column sorted by a hidden "MêsNúmero"). The
    /// caller must include it as a raw/group field for this to take effect,
    /// exactly like the TS `sortBy in sample` guard in `visualSort.ts`.
    #[serde(default)]
    pub sort_by_column: Option<String>,
    #[serde(default)]
    pub sort_order: String, // "asc" | "desc", default asc
    /// Keep only the first N rows after sorting (0 = no Top N).
    #[serde(default)]
    pub top_n: usize,
    /// Pagination window applied after sort + Top N.
    #[serde(default)]
    pub offset: usize,
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct NativeTableRow {
    /// One JSON value per entry of `NativeTableQueryResult::columns`, in order.
    pub values: Vec<JsonValue>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeTableQueryResult {
    pub columns: Vec<String>,
    /// The requested page (`offset..offset+limit`) of the sorted/Top-N'd result.
    pub rows: Vec<NativeTableRow>,
    /// Total number of rows AFTER grouping/Top N but BEFORE pagination, so the
    /// frontend can page/scroll without ever receiving the full set.
    pub total_row_count: usize,
    /// Value columns in the total row, each evaluated by the engine in the
    /// TOTAL filter context (NOT a client-side sum of the returned page).
    pub total_row: Option<NativeTableRow>,
    /// v0.11 Rodada 2, Frente E: min/max of EVERY row of the result (not just
    /// the returned page) for each numeric column — conditional-formatting
    /// gradients (`styleForTotalCell`/`getFieldFormat`) need the TRUE
    /// min/max of the full set, not just what happens to be on the current
    /// page. Keyed by column name (see `columns`); absent for non-numeric
    /// columns or columns with no numeric values at all.
    #[serde(default)]
    pub column_min_max: HashMap<String, (f64, f64)>,
    pub query_time_ms: f64,
    pub engine: String,
}

/// Builds grouped table rows recursively, one `group_fields` level at a
/// time, so each level's distinct values are only those actually present
/// under the levels above it (never a full cross product).
fn build_grouped_table_rows(
    model: &DaxModel,
    req: &NativeTableQueryRequest,
    ctx: &FilterContext,
    levels: &[String],
    acc: &mut Vec<JsonValue>,
    out: &mut Vec<Vec<JsonValue>>,
) {
    if levels.is_empty() {
        let agg = req.aggregation.as_deref().unwrap_or("SUM");
        let mut row = acc.clone();
        for vf in &req.value_fields {
            row.push(
                eval_field_opt(model, ctx, &req.table_id, vf, agg)
                    .map(JsonValue::from)
                    .unwrap_or(JsonValue::Null),
            );
        }
        out.push(row);
        return;
    }
    let fake_req = NativeVisualQueryRequest {
        table_id: req.table_id.clone(),
        ..Default::default()
    };
    let (tbl_name, col_name, groups) = collect_groups(
        model,
        &fake_req,
        ctx,
        &NativeGroupLevel { field: levels[0].clone(), date_part: None },
    );
    for g in groups {
        if g.label.is_empty() {
            continue;
        }
        let mut ctx2 = ctx.clone();
        ctx2.set_column_filter(&tbl_name, &col_name, g.allowed.clone());
        acc.push(g.key.clone());
        build_grouped_table_rows(model, req, &ctx2, &levels[1..], acc, out);
        acc.pop();
    }
}

/// Executes a native "table" visual query over ALL rows of the model (no
/// 5.000-row preview cap). See module header above for the design.
pub fn execute_table_query(
    model: &DaxModel,
    req: &NativeTableQueryRequest,
) -> Result<NativeTableQueryResult, String> {
    let t0 = Instant::now();
    let base_ctx = build_filter_context(&req.filters, model);

    let (columns, mut all_rows): (Vec<String>, Vec<Vec<JsonValue>>) = if !req.group_fields.is_empty() {
        let mut cols = req.group_fields.clone();
        cols.extend(req.value_fields.iter().cloned());
        let mut out = Vec::new();
        build_grouped_table_rows(model, req, &base_ctx, &req.group_fields, &mut Vec::new(), &mut out);
        (cols, out)
    } else {
        // Raw/detail rows ("não resumir"): one row per visible fact row.
        let mut cols = req.raw_fields.clone();
        cols.extend(req.value_fields.iter().cloned());
        let tbl = model
            .get_table(&req.table_id)
            .ok_or_else(|| format!("tabela '{}' não encontrada", req.table_id))?;
        let raw_idx: Vec<Option<usize>> = req.raw_fields.iter().map(|f| tbl.get_col_idx(f)).collect();
        let mut out = Vec::new();
        for r_idx in model.get_visible_row_indices(&tbl.name, &base_ctx) {
            let mut row = Vec::with_capacity(cols.len());
            for cidx in &raw_idx {
                row.push(match cidx {
                    Some(c) => tbl.rows[r_idx][*c].to_json(),
                    None => JsonValue::Null,
                });
            }
            // Value fields in raw mode show the row's own column value when
            // it IS a plain column (no aggregation makes sense per-row);
            // measures fall back to the table-wide total context — a known
            // gap, see docs/V011.md Rodada 2 Frente E report.
            for vf in &req.value_fields {
                let clean = vf.trim().trim_start_matches('Σ').trim();
                if let Some(c) = tbl.get_col_idx(clean) {
                    row.push(tbl.rows[r_idx][c].to_json());
                } else {
                    row.push(
                        eval_field_opt(model, &base_ctx, &req.table_id, clean, req.aggregation.as_deref().unwrap_or("SUM"))
                            .map(JsonValue::from)
                            .unwrap_or(JsonValue::Null),
                    );
                }
            }
            out.push(row);
        }
        (cols, out)
    };

    if let Some(sort_field) = req.sort_field.as_deref() {
        let effective_sort_col = req
            .sort_by_column
            .as_deref()
            .filter(|c| columns.iter().any(|col| col == c))
            .unwrap_or(sort_field);
        if let Some(sort_idx) = columns.iter().position(|c| c == effective_sort_col) {
            let desc = req.sort_order.eq_ignore_ascii_case("desc");
            all_rows.sort_by(|a, b| {
                let ord = cmp_json_for_sort(&a[sort_idx], &b[sort_idx]);
                if desc { ord.reverse() } else { ord }
            });
        }
    }

    if req.top_n > 0 && all_rows.len() > req.top_n {
        all_rows.truncate(req.top_n);
    }

    let total_row_count = all_rows.len();
    let mut column_min_max: HashMap<String, (f64, f64)> = HashMap::new();
    for (cidx, col) in columns.iter().enumerate() {
        let mut min: Option<f64> = None;
        let mut max: Option<f64> = None;
        for row in &all_rows {
            if let Some(n) = row.get(cidx).and_then(JsonValue::as_f64) {
                min = Some(min.map_or(n, |m| m.min(n)));
                max = Some(max.map_or(n, |m| m.max(n)));
            }
        }
        if let (Some(min), Some(max)) = (min, max) {
            column_min_max.insert(col.clone(), (min, max));
        }
    }
    let offset = req.offset.min(all_rows.len());
    let end = req.limit.map(|l| (offset + l).min(all_rows.len())).unwrap_or(all_rows.len());
    let page: Vec<NativeTableRow> = all_rows[offset..end]
        .iter()
        .cloned()
        .map(|values| NativeTableRow { values })
        .collect();

    let agg = req.aggregation.as_deref().unwrap_or("SUM");
    let total_row = if !req.value_fields.is_empty() {
        let mut vals = vec![JsonValue::Null; req.group_fields.len().max(req.raw_fields.len())];
        for vf in &req.value_fields {
            vals.push(
                eval_field_opt(model, &base_ctx, &req.table_id, vf, agg)
                    .map(JsonValue::from)
                    .unwrap_or(JsonValue::Null),
            );
        }
        Some(NativeTableRow { values: vals })
    } else {
        None
    };

    Ok(NativeTableQueryResult {
        columns,
        rows: page,
        total_row_count,
        total_row,
        column_min_max,
        query_time_ms: (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0,
        engine: "rust-native".to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::sample_model;
    use crate::dax::{DaxMeasureInput, DaxModelSyncPayload, DaxRelationshipInput, DaxTableInput};

    #[test]
    fn test_native_table_query_grouped_sort_total_over_all_rows() {
        let model = sample_model();
        let res = execute_table_query(
            &model,
            &NativeTableQueryRequest {
                table_id: "fVendas".into(),
                group_fields: vec!["Categoria".into()],
                value_fields: vec!["Receita".into()],
                aggregation: Some("SUM".into()),
                sort_field: Some("Receita".into()),
                sort_order: "desc".into(),
                limit: Some(10),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(res.columns, vec!["Categoria", "Receita"]);
        // B=200 > A=150(100+50) -> sorted desc by Receita
        assert_eq!(res.rows.len(), 2);
        assert_eq!(res.rows[0].values, vec![JsonValue::from("B"), JsonValue::from(200.0)]);
        assert_eq!(res.rows[1].values, vec![JsonValue::from("A"), JsonValue::from(150.0)]);
        assert_eq!(res.total_row_count, 2);
        // Total row: engine measure in TOTAL context (350), not a sum of the page's two rows re-added
        assert_eq!(res.total_row.unwrap().values.last().unwrap(), &JsonValue::from(350.0));
        assert_eq!(res.engine, "rust-native");
    }

    #[test]
    fn test_native_table_query_raw_rows_topn_and_pagination() {
        let model = sample_model();
        // Raw ("não resumir"): one row per fact row, sorted by raw Valor asc, Top 2.
        let res = execute_table_query(
            &model,
            &NativeTableQueryRequest {
                table_id: "fVendas".into(),
                raw_fields: vec!["Categoria".into()],
                value_fields: vec!["Valor".into()],
                sort_field: Some("Valor".into()),
                sort_order: "asc".into(),
                top_n: 2,
                offset: 0,
                limit: Some(1),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(res.columns, vec!["Categoria", "Valor"]);
        // After Top N=2 the universe is [50 (A), 100 (A)]; with limit=1 only the first page row comes back.
        assert_eq!(res.total_row_count, 2);
        assert_eq!(res.rows.len(), 1);
        assert_eq!(res.rows[0].values[0], JsonValue::from("A"));
        assert_eq!(res.rows[0].values[1].as_f64(), Some(50.0)); // raw column renders as an integer JSON number (50, not 50.0)
        // Total row sums the RAW column over the full (unpaginated, pre-TopN) table via the engine: 100+50+200=350,
        // never the client-visible page's 50.
        assert_eq!(res.total_row.unwrap().values.last().unwrap(), &JsonValue::from(350.0));
    }

    #[test]
    fn test_native_table_query_closed_form_total_over_20000_rows() {
        // SUM(1..20000) = 20000*20001/2 = 200010000 (closed form), with every
        // row read through `get_visible_row_indices` — never a 5.000-row preview.
        let mut model = DaxModel::new();
        let mut rows = Vec::with_capacity(20_000);
        for i in 1..=20_000i64 {
            let mut m = serde_json::Map::new();
            m.insert("Categoria".into(), serde_json::Value::String("All".into()));
            m.insert("Valor".into(), serde_json::json!(i));
            rows.push(m);
        }
        model.sync_from_payload(DaxModelSyncPayload { functions: vec![],
            tables: vec![DaxTableInput { calculation_group: None,  column_format_strings: Default::default(),
                duckdb_table: None,
                name: "fBig".into(),
                columns: vec!["Categoria".into(), "Valor".into()],
                rows,
                column_types: vec![],
                sort_by_columns: Default::default(),
                is_calculated: false,
                expression: None,
                calculated_columns: ::std::collections::HashMap::new(),
            }],
            relationships: Vec::<DaxRelationshipInput>::new(),
            measures: vec![DaxMeasureInput { name: "Total".into(),
                table_name: "fBig".into(),
                formula: "SUM(fBig[Valor])".into(), format_string: None }],
        });

        let res = execute_table_query(
            &model,
            &NativeTableQueryRequest {
                table_id: "fBig".into(),
                group_fields: vec!["Categoria".into()],
                value_fields: vec!["Total".into()],
                limit: Some(10),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(res.rows.len(), 1);
        assert_eq!(res.rows[0].values, vec![JsonValue::from("All"), JsonValue::from(200_010_000.0)]);
        assert_eq!(res.total_row.unwrap().values.last().unwrap(), &JsonValue::from(200_010_000.0));
    }

    #[test]
    fn test_native_table_query_column_min_max_over_full_result_not_page() {
        let model = sample_model();
        let res = execute_table_query(
            &model,
            &NativeTableQueryRequest {
                table_id: "fVendas".into(),
                group_fields: vec!["Categoria".into()],
                value_fields: vec!["Receita".into()],
                aggregation: Some("SUM".into()),
                limit: Some(1), // page has only 1 row, but min/max must cover BOTH (A=150, B=200)
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(res.rows.len(), 1);
        assert_eq!(res.total_row_count, 2);
        let (min, max) = res.column_min_max.get("Receita").copied().expect("Receita min/max");
        assert_eq!((min, max), (150.0, 200.0));
    }

    #[test]
    fn test_native_table_query_sort_by_column_overrides_sort_field() {
        let model = sample_model();
        // Sort by "Receita" (B=200 desc > A=150) instead of "Categoria"'s own
        // alphabetical order — mirrors a hidden sortByColumn driving a text column.
        let res = execute_table_query(
            &model,
            &NativeTableQueryRequest {
                table_id: "fVendas".into(),
                group_fields: vec!["Categoria".into()],
                value_fields: vec!["Receita".into()],
                aggregation: Some("SUM".into()),
                sort_field: Some("Categoria".into()),
                sort_by_column: Some("Receita".into()),
                sort_order: "desc".into(),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(res.rows[0].values[0], JsonValue::from("B"));
        assert_eq!(res.rows[1].values[0], JsonValue::from("A"));
    }

}
