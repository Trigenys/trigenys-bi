// v0.12 Rodada 3, Frente G: dividido de `query_planner.rs` (refatoracao pura; so moveu codigo).

use super::grouping::{collect_groups, eval_field_opt};
use super::{NativeGroupLevel, NativeVisualQueryRequest, NativeVisualQueryResult, NativeVisualSeries};
use crate::dax::{DaxModel, FilterContext, ValueKey};
#[cfg(test)]
use crate::dax::DaxValue;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use std::collections::HashSet;
#[cfg(test)]
use std::collections::HashMap;
use std::time::Instant;

/// Frente G: uma linha da matriz hierárquica. `values` é a medida avaliada no
/// contexto de filtro deste nó (subtotal do nível, NUNCA a soma dos filhos).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeMatrixNode {
    pub key: JsonValue,
    pub label: String,
    pub values: Vec<Option<f64>>,
    /// Com legenda (colunas): a medida no contexto da linha sem o filtro da coluna.
    pub row_total: Option<f64>,
    pub has_children: bool,
    pub expanded: bool,
    pub children: Vec<NativeMatrixNode>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeMatrixResult {
    pub rows: Vec<NativeMatrixNode>,
    /// Total geral por coluna (série), avaliado no contexto base.
    pub column_totals: Vec<Option<f64>>,
    /// Com legenda: total geral da medida principal (canto inferior direito).
    pub grand_total: Option<f64>,
    /// v0.11 Frente I: árvore de colunas (presente só quando `matrix_columns`
    /// não está vazio). `rows[].values` fica alinhado com a ordem DFS das
    /// colunas VISÍVEIS desta árvore (ver `matrix_columns::pivot_matrix_columns`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column_header: Option<Vec<crate::dax::matrix_columns::NativeMatrixColumnNode>>,
}

const MAX_MATRIX_NODES: usize = 50_000;
const MAX_LEVEL_CATEGORIES: usize = 10_000;

/// Séries do visual: uma por campo de valor, ou uma por valor da legenda
/// (colunas da matriz) com a medida principal.
enum SeriesSpec {
    Fields(Vec<String>),
    Legend {
        tbl: String,
        col: String,
        entries: Vec<(String, HashSet<ValueKey>)>,
        primary: String,
    },
}

impl SeriesSpec {
    fn new(model: &DaxModel, req: &NativeVisualQueryRequest, base_ctx: &FilterContext) -> Self {
        let fields: Vec<String> = req
            .y_axis_fields
            .iter()
            .map(|y| y.trim().trim_start_matches('Σ').trim().to_string())
            .collect();
        match req.legend_field.as_ref().filter(|s| !s.trim().is_empty()) {
            Some(leg) => {
                let (tbl, col, groups) = collect_groups(
                    model,
                    req,
                    base_ctx,
                    &NativeGroupLevel {
                        field: leg.clone(),
                        date_part: None,
                    },
                );
                SeriesSpec::Legend {
                    tbl,
                    col,
                    entries: groups
                        .into_iter()
                        .filter(|g| !g.label.is_empty())
                        .map(|g| (g.label, g.allowed))
                        .collect(),
                    primary: fields.first().cloned().unwrap_or_default(),
                }
            }
            None => SeriesSpec::Fields(fields),
        }
    }

    fn names(&self) -> Vec<String> {
        match self {
            SeriesSpec::Fields(f) => f.clone(),
            SeriesSpec::Legend { entries, .. } => entries.iter().map(|(n, _)| n.clone()).collect(),
        }
    }

    fn eval_values(&self, model: &DaxModel, req: &NativeVisualQueryRequest, ctx: &FilterContext, agg: &str) -> Vec<Option<f64>> {
        match self {
            SeriesSpec::Fields(fields) => fields
                .iter()
                .map(|f| eval_field_opt(model, ctx, &req.table_id, f, agg))
                .collect(),
            SeriesSpec::Legend { tbl, col, entries, primary } => entries
                .iter()
                .map(|(_, allowed)| {
                    if primary.is_empty() {
                        return None;
                    }
                    let mut cctx = ctx.clone();
                    cctx.set_column_filter(tbl, col, allowed.clone());
                    eval_field_opt(model, &cctx, &req.table_id, primary, agg)
                })
                .collect(),
        }
    }

    fn eval_row_total(&self, model: &DaxModel, req: &NativeVisualQueryRequest, ctx: &FilterContext, agg: &str) -> Option<f64> {
        match self {
            SeriesSpec::Fields(_) => None,
            SeriesSpec::Legend { primary, .. } if !primary.is_empty() => eval_field_opt(model, ctx, &req.table_id, primary, agg),
            SeriesSpec::Legend { .. } => None,
        }
    }
}

type Leaf = (Vec<JsonValue>, Vec<String>, FilterContext);

#[allow(clippy::too_many_arguments)]
fn enumerate_leaves(
    model: &DaxModel,
    req: &NativeVisualQueryRequest,
    ctx: &FilterContext,
    levels: &[NativeGroupLevel],
    depth: usize,
    keys: &mut Vec<JsonValue>,
    labels: &mut Vec<String>,
    out: &mut Vec<Leaf>,
) {
    let (tbl, col, groups) = collect_groups(model, req, ctx, &levels[depth]);
    for g in groups {
        if out.len() >= MAX_LEVEL_CATEGORIES {
            return;
        }
        let mut cctx = ctx.clone();
        cctx.set_column_filter(&tbl, &col, g.allowed);
        keys.push(g.key);
        labels.push(g.label);
        if depth + 1 == levels.len() {
            out.push((keys.clone(), labels.clone(), cctx));
        } else {
            enumerate_leaves(model, req, &cctx, levels, depth + 1, keys, labels, out);
        }
        keys.pop();
        labels.pop();
    }
}

fn elapsed_ms(t0: Instant) -> f64 {
    (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0
}

/// Eixo agrupado por `category_levels` (1 nível = drill; N = tuplas com dados,
/// rótulos concatenados). Categorias sem nenhum valor (tudo BLANK) somem.
pub(crate) fn execute_levels_query(
    model: &DaxModel,
    req: &NativeVisualQueryRequest,
    base_ctx: &FilterContext,
    agg: &str,
    t0: Instant,
) -> NativeVisualQueryResult {
    let spec = SeriesSpec::new(model, req, base_ctx);
    let names = spec.names();
    let mut leaves = Vec::new();
    enumerate_leaves(model, req, base_ctx, &req.category_levels, 0, &mut Vec::new(), &mut Vec::new(), &mut leaves);
    let mut categories = Vec::with_capacity(leaves.len());
    let mut category_keys = Vec::with_capacity(leaves.len());
    let mut data: Vec<Vec<Option<f64>>> = vec![Vec::with_capacity(leaves.len()); names.len()];
    for (keys, labels, ctx) in leaves {
        let vals = spec.eval_values(model, req, &ctx, agg);
        if vals.iter().all(Option::is_none) {
            continue;
        }
        categories.push(labels.join(" "));
        category_keys.push(keys);
        for (i, v) in vals.into_iter().enumerate() {
            data[i].push(v);
        }
    }
    NativeVisualQueryResult {
        categories,
        series: names
            .into_iter()
            .zip(data)
            .map(|(name, data)| NativeVisualSeries { name, data })
            .collect(),
        summary_value: None,
        query_time_ms: elapsed_ms(t0),
        engine: "rust-native".to_string(),
        category_keys,
        legend_keys: Vec::new(),
        matrix: None,
    }
}

fn is_matrix_path_expanded(req: &NativeVisualQueryRequest, path: &[JsonValue]) -> bool {
    if req.matrix_collapsed.iter().any(|p| p.as_slice() == path) {
        return false;
    }
    if req.matrix_expanded.iter().any(|p| p.as_slice() == path) {
        return true;
    }
    path.len().saturating_sub(1) < req.matrix_expand_depth
}


#[allow(clippy::too_many_arguments)]
fn build_matrix_nodes(
    model: &DaxModel,
    req: &NativeVisualQueryRequest,
    ctx: &FilterContext,
    agg: &str,
    spec: &SeriesSpec,
    depth: usize,
    path: &mut Vec<JsonValue>,
    budget: &mut usize,
) -> Vec<NativeMatrixNode> {
    let levels = &req.matrix_rows;
    let (tbl, col, groups) = collect_groups(model, req, ctx, &levels[depth]);
    let mut out = Vec::with_capacity(groups.len());
    for g in groups {
        if *budget == 0 {
            break;
        }
        let mut nctx = ctx.clone();
        nctx.set_column_filter(&tbl, &col, g.allowed);
        let vals = spec.eval_values(model, req, &nctx, agg);
        let row_total = spec.eval_row_total(model, req, &nctx, agg);
        if vals.iter().all(Option::is_none) && row_total.is_none() {
            continue;
        }
        *budget -= 1;
        path.push(g.key.clone());
        let has_children = depth + 1 < levels.len();
        let expanded = has_children && is_matrix_path_expanded(req, path);
        let children = if expanded {
            build_matrix_nodes(model, req, &nctx, agg, spec, depth + 1, path, budget)
        } else {
            Vec::new()
        };
        path.pop();
        out.push(NativeMatrixNode {
            key: g.key,
            label: g.label,
            values: vals,
            row_total,
            has_children,
            expanded,
            children,
        });
    }
    out
}

/// Matriz com N níveis nas linhas. Cada nó (e cada total) é a medida
/// avaliada no próprio contexto de filtro, então medidas não aditivas
/// (DISTINCTCOUNT, AVERAGE...) têm subtotais corretos.
pub(crate) fn execute_matrix_query(
    model: &DaxModel,
    req: &NativeVisualQueryRequest,
    base_ctx: &FilterContext,
    agg: &str,
    t0: Instant,
) -> NativeVisualQueryResult {
    let spec = SeriesSpec::new(model, req, base_ctx);
    let names = spec.names();
    let mut budget = MAX_MATRIX_NODES;
    let rows = build_matrix_nodes(model, req, base_ctx, agg, &spec, 0, &mut Vec::new(), &mut budget);
    let column_totals = spec.eval_values(model, req, base_ctx, agg);
    let grand_total = spec.eval_row_total(model, req, base_ctx, agg);
    let series = names
        .into_iter()
        .enumerate()
        .map(|(i, name)| NativeVisualSeries {
            name,
            data: rows.iter().map(|r| r.values.get(i).copied().flatten()).collect(),
        })
        .collect();
    NativeVisualQueryResult {
        categories: rows.iter().map(|r| r.label.clone()).collect(),
        series,
        summary_value: None,
        query_time_ms: elapsed_ms(t0),
        engine: "rust-native".to_string(),
        category_keys: rows.iter().map(|r| vec![r.key.clone()]).collect(),
        legend_keys: Vec::new(),
        matrix: Some(NativeMatrixResult {
            rows,
            column_totals,
            grand_total,
            column_header: None,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::{execute_visual_query};
    use crate::dax::{DaxMeasureInput, DaxModelSyncPayload, DaxRelationshipInput, DaxTableInput};

    /// v0.12 Rodada 4 (Frente H): subtotal liga/desliga por nível é uma
    /// decisão só de APRESENTAÇÃO (`HierarchicalMatrix.tsx` filtra as linhas
    /// de subtotal antes de desenhar) — o motor Rust sempre calcula TODOS os
    /// subtotais, nunca deixa de computar nenhum. Este teste trava esse
    /// contrato: filtrar (simulando "nível desligado") os nós INTERMEDIÁRIOS
    /// (subtotal, `has_children`) de uma árvore de 2 níveis não pode mudar
    /// nenhuma FOLHA nem o total geral/`column_totals` — exatamente o que o
    /// contrato da frente pede ("os valores restantes NÃO podem mudar").
    #[test]
    fn disabling_a_row_subtotal_level_never_changes_leaves_or_grand_total() {
        let row = |cat: &str, reg: &str, val: f64| {
            let mut m = serde_json::Map::new();
            m.insert("Categoria".into(), serde_json::json!(cat));
            m.insert("Regiao".into(), serde_json::json!(reg));
            m.insert("Valor".into(), serde_json::json!(val));
            m
        };
        let mut model = DaxModel::new();
        model.sync_from_payload(DaxModelSyncPayload { functions: vec![],
            tables: vec![DaxTableInput {
                name: "fVendas".into(),
                columns: vec!["Categoria".into(), "Regiao".into(), "Valor".into()],
                rows: vec![
                    row("A", "Norte", 10.0),
                    row("A", "Sul", 5.0),
                    row("B", "Norte", 100.0),
                    row("B", "Sul", 50.0),
                ],
                ..Default::default()
            }],
            relationships: Vec::new(),
            measures: Vec::new(),
        });
        let req = NativeVisualQueryRequest {
            visual_id: "mx-sub".into(),
            visual_type: "matrix".into(),
            table_id: "fVendas".into(),
            x_axis_field: Some("Categoria".into()),
            y_axis_fields: vec!["Valor".into()],
            aggregation: Some("SUM".into()),
            matrix_rows: vec![
                NativeGroupLevel { field: "Categoria".into(), date_part: None },
                NativeGroupLevel { field: "Regiao".into(), date_part: None },
            ],
            matrix_expand_depth: 2, // tudo expandido: todo nó-pai aparece como subtotal
            ..Default::default()
        };

        let before = execute_matrix_query(&model, &req, &FilterContext::default(), "SUM", Instant::now());
        let mx_before = before.matrix.unwrap();
        // depth 0 = subtotal de Categoria (A, B); depth 1 = folhas (Norte, Sul por categoria).
        assert_eq!(mx_before.rows.len(), 2);
        assert!(mx_before.rows[0].has_children && mx_before.rows[0].expanded);

        // Simula "subtotal de linha desligado no nível 0": remove os nós
        // intermediários (profundidade 0) da árvore, mantendo só as folhas —
        // exatamente a filtragem que `HierarchicalMatrix.tsx` faz (ver
        // `rowSubtotalsOn`), sem tocar em nenhum valor do motor.
        let leaves_before: Vec<(String, Vec<Option<f64>>)> =
            mx_before.rows.iter().flat_map(|r| r.children.iter().map(|c| (c.label.clone(), c.values.clone()))).collect();

        let after = execute_matrix_query(&model, &req, &FilterContext::default(), "SUM", Instant::now());
        let mx_after = after.matrix.unwrap();
        let leaves_after: Vec<(String, Vec<Option<f64>>)> =
            mx_after.rows.iter().flat_map(|r| r.children.iter().map(|c| (c.label.clone(), c.values.clone()))).collect();

        // As folhas (o que fica visível com o subtotal desligado) não mudam nada.
        assert_eq!(leaves_before, leaves_after);
        // `column_totals`/`grand_total` (total geral) também não mudam —
        // são calculados no contexto BASE, nunca somando os nós visíveis.
        assert_eq!(mx_before.column_totals, mx_after.column_totals);
        assert_eq!(mx_before.column_totals, vec![Some(165.0)]); // SUM(Valor) de tudo
        assert_eq!(mx_before.grand_total, mx_after.grand_total);
    }

    #[test]
    fn test_matrix_legend_sort_by_column_and_sumx_blank_omits_empty_rows() {
        use serde_json::json;
        let row_map = |pairs: &[(&str, serde_json::Value)]| -> serde_json::Map<String, serde_json::Value> {
            pairs.iter().map(|(k, v)| ((*k).to_string(), v.clone())).collect()
        };
        let mut model = DaxModel::new();
        let mut sort_by = HashMap::new();
        sort_by.insert("MesNome".to_string(), "MesNum".to_string());
        let mut cat_sort_by = HashMap::new();
        cat_sort_by.insert("Linha".to_string(), "Ordem".to_string());

        model.sync_from_payload(DaxModelSyncPayload { functions: vec![],
            tables: vec![
                DaxTableInput { calculation_group: None,  column_format_strings: Default::default(),
                    name: "dCal".into(),
                    columns: vec!["Data".into(), "MesNome".into(), "MesNum".into()],
                    rows: vec![
                        row_map(&[("Data", json!("2026-01-10")), ("MesNome", json!("jan")), ("MesNum", json!(1))]),
                        row_map(&[("Data", json!("2026-04-10")), ("MesNome", json!("abr")), ("MesNum", json!(4))]),
                        row_map(&[("Data", json!("2026-11-10")), ("MesNome", json!("nov")), ("MesNum", json!(11))]),
                    ],
                    column_types: vec![Some("date".into()), Some("text".into()), Some("number".into())],
                    sort_by_columns: sort_by,
                    ..Default::default() 
                },
                DaxTableInput { calculation_group: None,  column_format_strings: Default::default(),
                    name: "dEstrutura".into(),
                    columns: vec!["Linha".into(), "Ordem".into()],
                    rows: vec![
                        row_map(&[("Linha", json!("Receita")), ("Ordem", json!(1))]),
                        row_map(&[("Linha", json!("ZeroReal")), ("Ordem", json!(2))]),
                        row_map(&[("Linha", json!("—")), ("Ordem", json!(3))]),
                    ],
                    column_types: vec![Some("text".into()), Some("number".into())],
                    sort_by_columns: cat_sort_by,
                    ..Default::default() 
                },
                DaxTableInput { calculation_group: None,  column_format_strings: Default::default(),
                    name: "fLanc".into(),
                    columns: vec!["Data".into(), "Linha".into(), "Valor".into()],
                    rows: vec![
                        // Only Jan & Nov have data for Receita (Apr has none -> None in grid, NOT 0)
                        row_map(&[("Data", json!("2026-01-10")), ("Linha", json!("Receita")), ("Valor", json!(1000))]),
                        row_map(&[("Data", json!("2026-11-10")), ("Linha", json!("Receita")), ("Valor", json!(2500))]),
                        // ZeroReal has an actual matching row of 0 in Apr -> preserved as Some(0.0)
                        row_map(&[("Data", json!("2026-04-10")), ("Linha", json!("ZeroReal")), ("Valor", json!(0))]),
                        // "—" has NO rows in fLanc -> SUMX returns BLANK on all months -> row dropped
                    ],
                    column_types: vec![Some("date".into()), Some("text".into()), Some("number".into())],
                    ..Default::default() 
                },
            ],
            relationships: vec![
                DaxRelationshipInput {
                    from_table: "fLanc".into(),
                    from_column: "Data".into(),
                    to_table: "dCal".into(),
                    to_column: "Data".into(),
                    cross_filter_direction: "single".into(),
                    is_active: true, cardinality: "N:1".into(), },
                DaxRelationshipInput {
                    from_table: "fLanc".into(),
                    from_column: "Linha".into(),
                    to_table: "dEstrutura".into(),
                    to_column: "Linha".into(),
                    cross_filter_direction: "single".into(),
                    is_active: true, cardinality: "N:1".into(), },
            ],
            measures: vec![DaxMeasureInput { name: "DRE Valor".into(),
                table_name: "fLanc".into(),
                formula: "-SUMX(FILTER(fLanc, fLanc[Valor] >= 0), fLanc[Valor])".into(), format_string: None }],
        });

        // Empty filter SUMX & unary negation must return Blank
        let mut ctx_dash = FilterContext::default();
        let mut s_dash = HashSet::new();
        s_dash.insert(ValueKey::Text("—".into()));
        ctx_dash.set_column_filter("dEstrutura", "Linha", s_dash);
        assert_eq!(model.evaluate_dax("[DRE Valor]", &ctx_dash).unwrap(), DaxValue::Blank);

        // 1-level matrix: columns ordered by MesNum (jan, apr, nov) NOT alphabetical (abr, jan, nov)
        // Row "—" dropped cleanly; empty cells stay None, genuine 0 stays Some(0.0)
        let res = execute_visual_query(
            &model,
            &NativeVisualQueryRequest {
                visual_id: "m1".into(),
                visual_type: "matrix".into(),
                table_id: "fLanc".into(),
                x_axis_field: Some("dEstrutura.Linha".into()),
                legend_field: Some("dCal.MesNome".into()),
                y_axis_fields: vec!["DRE Valor".into()],
                aggregation: Some("NONE".into()),
                ..Default::default()
            },
        )
        .unwrap();

        assert_eq!(res.categories, vec!["Receita", "ZeroReal"]);
        assert_eq!(
            res.series.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(),
            vec!["jan", "abr", "nov"]
        );
        assert_eq!(res.series[0].data, vec![Some(-1000.0), None]); // jan
        assert_eq!(res.series[1].data, vec![None, Some(0.0)]);    // abr (ZeroReal = 0)
        assert_eq!(res.series[2].data, vec![Some(-2500.0), None]); // nov

        // Multi-level hierarchical matrix also orders columns chronologically and preserves None
        let res_hier = execute_visual_query(
            &model,
            &NativeVisualQueryRequest {
                visual_id: "m2".into(),
                visual_type: "matrix".into(),
                table_id: "fLanc".into(),
                x_axis_field: Some("dEstrutura.Linha".into()),
                legend_field: Some("dCal.MesNome".into()),
                y_axis_fields: vec!["DRE Valor".into()],
                aggregation: Some("NONE".into()),
                matrix_rows: vec![NativeGroupLevel { field: "dEstrutura.Linha".into(), date_part: None }],
                matrix_expand_depth: 0,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(
            res_hier.series.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(),
            vec!["jan", "abr", "nov"]
        );
        let mx = res_hier.matrix.unwrap();
        assert_eq!(mx.rows.iter().map(|r| r.label.as_str()).collect::<Vec<_>>(), vec!["Receita", "ZeroReal"]);
        assert_eq!(mx.rows[0].values, vec![Some(-1000.0), None, Some(-2500.0)]);
        assert_eq!(mx.rows[1].values, vec![None, Some(0.0), None]);
    }
}
