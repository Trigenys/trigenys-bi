// v0.12 Rodada 3, Frente G: dividido de `query_planner.rs` (refatoracao pura; so moveu codigo).

use super::grouping::{eval_field_opt, resolve_table_and_col};
use super::{collect_groups, NativeGroupLevel, NativeVisualQueryRequest};
use crate::dax::{build_filter_context, DaxModel, NativeFilterInput};
use serde::{Deserialize, Serialize};
#[cfg(test)]
use std::collections::HashMap;
use std::time::Instant;

// ===========================================================================
// v0.11 Rodada 2, Frente E: native "scatter" visual query, with Power-BI-style
// deterministic sampling (default cap mirrors Power BI's ~3.500 points) so a
// detail field with millions of distinct values never ships every point
// over IPC. Sampling is a fixed stride over the sorted point list, so the
// same input always yields the same sampled subset (no RNG).
// ===========================================================================

pub const SCATTER_DEFAULT_MAX_POINTS: usize = 3500;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeScatterQueryRequest {
    pub table_id: String,
    /// Field with one point per distinct value (Power BI's "Detalhes").
    pub detail_field: String,
    pub x_field: String,
    pub y_field: String,
    pub size_field: Option<String>,
    pub legend_field: Option<String>,
    pub aggregation: Option<String>,
    #[serde(default)]
    pub filters: Vec<NativeFilterInput>,
    /// 0 = use `SCATTER_DEFAULT_MAX_POINTS`.
    #[serde(default)]
    pub max_points: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeScatterPoint {
    pub label: String,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub size: Option<f64>,
    pub legend: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeScatterQueryResult {
    pub points: Vec<NativeScatterPoint>,
    pub total_points: usize,
    pub sampled: bool,
    pub query_time_ms: f64,
    pub engine: String,
}

pub fn execute_scatter_query(
    model: &DaxModel,
    req: &NativeScatterQueryRequest,
) -> Result<NativeScatterQueryResult, String> {
    let t0 = Instant::now();
    let base_ctx = build_filter_context(&req.filters, model);
    let agg = req.aggregation.as_deref().unwrap_or("SUM");

    let fake_req = NativeVisualQueryRequest {
        table_id: req.table_id.clone(),
        ..Default::default()
    };
    let (tbl_name, col_name, groups) = collect_groups(
        model,
        &fake_req,
        &base_ctx,
        &NativeGroupLevel { field: req.detail_field.clone(), date_part: None },
    );

    let mut all_points = Vec::with_capacity(groups.len());
    for g in groups {
        if g.label.is_empty() {
            continue;
        }
        let mut ctx2 = base_ctx.clone();
        ctx2.set_column_filter(&tbl_name, &col_name, g.allowed.clone());
        let x = eval_field_opt(model, &ctx2, &req.table_id, &req.x_field, agg);
        let y = eval_field_opt(model, &ctx2, &req.table_id, &req.y_field, agg);
        let size = req
            .size_field
            .as_deref()
            .and_then(|sf| eval_field_opt(model, &ctx2, &req.table_id, sf, agg));
        let legend = req.legend_field.as_deref().and_then(|lf| {
            let (lt, lc) = resolve_table_and_col(model, &req.table_id, lf);
            let tbl = model.get_table(&lt)?;
            let cidx = tbl.get_col_idx(&lc)?;
            model
                .get_visible_row_indices(&tbl.name, &ctx2)
                .first()
                .map(|&i| tbl.rows[i][cidx].as_display_string())
        });
        all_points.push(NativeScatterPoint { label: g.label, x, y, size, legend });
    }

    let total_points = all_points.len();
    let max_points = if req.max_points == 0 { SCATTER_DEFAULT_MAX_POINTS } else { req.max_points };
    let sampled = total_points > max_points;
    let points = if sampled {
        // Deterministic fixed-stride sample: evenly spread across the
        // (already deterministically ordered) point list, always picking
        // index 0 and walking by a float step to land close to `max_points`
        // samples without any randomness.
        let step = total_points as f64 / max_points as f64;
        let mut out = Vec::with_capacity(max_points);
        let mut i = 0.0f64;
        let mut seen = std::collections::HashSet::new();
        while out.len() < max_points && (i as usize) < total_points {
            let idx = i as usize;
            if seen.insert(idx) {
                out.push(all_points[idx].clone());
            }
            i += step;
        }
        out
    } else {
        all_points
    };

    Ok(NativeScatterQueryResult {
        points,
        total_points,
        sampled,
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
    fn test_native_scatter_query_points_per_detail_value() {
        let model = sample_model();
        let res = execute_scatter_query(
            &model,
            &NativeScatterQueryRequest {
                table_id: "fVendas".into(),
                detail_field: "Categoria".into(),
                x_field: "Qtd".into(),
                y_field: "Receita".into(),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(res.total_points, 2);
        assert!(!res.sampled);
        let mut by_label: HashMap<String, &NativeScatterPoint> =
            res.points.iter().map(|p| (p.label.clone(), p)).collect();
        let a = by_label.remove("A").unwrap();
        assert_eq!(a.x, Some(2.0)); // COUNTROWS over A's 2 rows
        assert_eq!(a.y, Some(150.0)); // SUM(Valor) over A's 2 rows (100+50)
        let b = by_label.remove("B").unwrap();
        assert_eq!(b.x, Some(1.0));
        assert_eq!(b.y, Some(200.0));
    }

    #[test]
    fn test_native_scatter_query_deterministic_sampling_caps_points() {
        let mut model = DaxModel::new();
        let mut rows = Vec::with_capacity(10);
        for i in 0..10 {
            let mut m = serde_json::Map::new();
            m.insert("Categoria".into(), serde_json::Value::String(format!("C{i}")));
            m.insert("Valor".into(), serde_json::json!(i as f64));
            rows.push(m);
        }
        model.sync_from_payload(DaxModelSyncPayload { functions: vec![],
            tables: vec![DaxTableInput { calculation_group: None,  column_format_strings: Default::default(),
                duckdb_table: None,
                name: "fPts".into(),
                columns: vec!["Categoria".into(), "Valor".into()],
                rows,
                column_types: vec![],
                sort_by_columns: Default::default(),
                is_calculated: false,
                expression: None,
                calculated_columns: ::std::collections::HashMap::new(),
            }],
            relationships: Vec::<DaxRelationshipInput>::new(),
            measures: vec![DaxMeasureInput { name: "V".into(),
                table_name: "fPts".into(),
                formula: "SUM(fPts[Valor])".into(), format_string: None }],
        });

        let req = NativeScatterQueryRequest {
            table_id: "fPts".into(),
            detail_field: "Categoria".into(),
            x_field: "V".into(),
            y_field: "V".into(),
            max_points: 3,
            ..Default::default()
        };
        let res1 = execute_scatter_query(&model, &req).unwrap();
        let res2 = execute_scatter_query(&model, &req).unwrap();
        assert_eq!(res1.total_points, 10);
        assert!(res1.sampled);
        assert!(res1.points.len() <= 3);
        // Deterministic: same input -> same sampled subset every time (no RNG).
        assert_eq!(
            res1.points.iter().map(|p| p.label.clone()).collect::<Vec<_>>(),
            res2.points.iter().map(|p| p.label.clone()).collect::<Vec<_>>()
        );
    }

}
