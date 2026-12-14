// v0.12 Rodada 3, Frente G: `query_planner.rs` (~2.900 linhas) dividido por
// responsabilidade (refatoracao pura; so moveu codigo, sem mudar
// assinaturas publicas nem comandos Tauri). Caminhos antigos
// (`crate::dax::query_planner::X`) continuam validos via `pub use` abaixo.
//
// - grouping.rs: valores distintos de um nivel (`collect_groups`,
//   `collect_sorted_entries`), chaves tipadas e o membro em branco.
// - fast_path.rs (+ fast_path_tests.rs, query_planner_star_bench.rs):
//   `try_vectorized_group_agg`/`try_vectorized_star_group_agg`.
// - table.rs: visual de tabela (paginacao, Top N, min/max).
// - scatter.rs: visual de dispersao com amostragem deterministica.
// - matrix.rs: matriz/drill com N niveis (`SeriesSpec`, `execute_matrix_query`).
// - mod.rs (este arquivo): tipos de request/response e o ponto de entrada
//   `execute_visual_query`.

mod grouping;
mod fast_path;
mod table;
mod scatter;
mod matrix;

pub(crate) use fast_path::{try_vectorized_group_agg, try_vectorized_star_group_agg};
pub(crate) use grouping::{
    collect_groups, collect_sorted_entries, eval_field_opt, eval_field_value,
    relationship_orphans_exist, resolve_table_and_col, LevelGroup,
};
pub use matrix::{NativeMatrixNode, NativeMatrixResult};
pub(crate) use matrix::{execute_levels_query, execute_matrix_query};
pub use scatter::{
    execute_scatter_query, NativeScatterPoint, NativeScatterQueryRequest, NativeScatterQueryResult,
    SCATTER_DEFAULT_MAX_POINTS,
};
pub use table::{execute_table_query, NativeTableQueryRequest, NativeTableQueryResult, NativeTableRow};

use crate::dax::{build_filter_context, functions, DaxModel, DaxValue, FilterContext, NativeFilterInput, ValueKey};
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use std::collections::HashSet;
use std::time::Instant;

/// v0.10 Frente G: um nível de agrupamento (eixo de drill ou linha de matriz).
/// `date_part` ("year" | "quarter" | "month" | "day") agrupa uma coluna de
/// data pela parte (hierarquia automática de datas).
fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeGroupLevel {
    pub field: String,
    #[serde(default)]
    pub date_part: Option<String>,
}

/// v0.10 Frente G: um passo do caminho de drill (valor escolhido num nível
/// acima do atual). Vira um `NativeFilterInput` concreto e entra no contexto
/// de filtro via `build_filter_context`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeDrillFilter {
    pub field: String,
    #[serde(default)]
    pub date_part: Option<String>,
    pub value: JsonValue,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeVisualQueryRequest {
    pub visual_id: String,
    pub visual_type: String,
    pub table_id: String,
    pub x_axis_field: Option<String>,
    pub legend_field: Option<String>,
    pub y_axis_fields: Vec<String>,
    pub aggregation: Option<String>,
    #[serde(default)]
    pub filters: Vec<NativeFilterInput>,
    /// Frente G: quando não vazio, substitui `x_axis_field` como agrupamento
    /// do eixo (1 nível = drill; N níveis = "expandir todos os níveis", com
    /// as categorias sendo as tuplas que têm dados).
    #[serde(default)]
    pub category_levels: Vec<NativeGroupLevel>,
    /// Frente G: caminho de drill (filtros dos níveis acima do atual).
    #[serde(default)]
    pub drill_filters: Vec<NativeDrillFilter>,
    /// Frente G: linhas da matriz (N níveis). Com 2+ níveis a resposta traz
    /// `matrix` (árvore com subtotais avaliados pelo motor em cada nível).
    #[serde(default)]
    pub matrix_rows: Vec<NativeGroupLevel>,
    /// Linhas com profundidade < `matrix_expand_depth` vêm expandidas.
    #[serde(default)]
    pub matrix_expand_depth: usize,
    /// Caminhos (chaves de cada nível) expandidos individualmente (+).
    #[serde(default)]
    pub matrix_expanded: Vec<Vec<JsonValue>>,
    /// Caminhos recolhidos individualmente (−), vencem `matrix_expand_depth`.
    #[serde(default)]
    pub matrix_collapsed: Vec<Vec<JsonValue>>,
    /// v0.11 Frente I: níveis nas COLUNAS da matriz (N níveis). Com 1+ nível,
    /// `matrix.columnHeader` traz a árvore de colunas (subtotal por nível,
    /// avaliado pelo motor no contexto da própria coluna) e `rows[].values`
    /// passa a ter 1 valor por coluna VISÍVEL (folha ou subtotal recolhido),
    /// na mesma ordem de `matrix.columnHeader` achatado (DFS).
    #[serde(default)]
    pub matrix_columns: Vec<NativeGroupLevel>,
    /// Nós de coluna com profundidade < este valor vêm expandidos.
    #[serde(default)]
    pub matrix_column_expand_depth: usize,
    /// Caminhos (chaves de cada nível de coluna) expandidos individualmente (+).
    #[serde(default)]
    pub matrix_column_expanded: Vec<Vec<JsonValue>>,
    /// Caminhos de coluna recolhidos individualmente (−).
    #[serde(default)]
    pub matrix_column_collapsed: Vec<Vec<JsonValue>>,
    /// v0.13 Rodada 2, Frente F: subtotal de coluna ligado/desligado por
    /// NÍVEL de `matrix_columns` (índice = profundidade), paridade com
    /// `matrixFormat.columnSubtotals` (v0.12). Nível sem entrada (índice
    /// fora do vetor) é tratado como ligado — ver `column_subtotal_on`.
    #[serde(default)]
    pub matrix_column_subtotals: Vec<bool>,
    /// Liga/desliga GERAL dos subtotais de coluna (`matrixFormat.columnSubtotalsEnabled`);
    /// combina com `matrix_column_subtotals` (os dois precisam estar ligados).
    #[serde(default = "default_true")]
    pub matrix_column_subtotals_enabled: bool,
    /// v0.11 Rodada 2, Frente E: Cálculos Visuais avaliados no Rust sobre a
    /// grade (`categories`/`series`) já computada por este request — ver
    /// `dax::visual_calcs::formula`. Fica fora de `supportsNativeRustQuery`
    /// em `VisualCard.tsx` até esta ligação existir; com ela, visuais com
    /// Cálculos Visuais também passam a usar o caminho nativo.
    #[serde(default)]
    pub visual_calculations: Vec<crate::dax::visual_calcs::formula::NativeVisualCalcRequest>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeVisualSeries {
    pub name: String,
    pub data: Vec<Option<f64>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeVisualQueryResult {
    pub categories: Vec<String>,
    pub series: Vec<NativeVisualSeries>,
    pub summary_value: Option<f64>,
    pub query_time_ms: f64,
    pub engine: String,
    /// Frente G (v0.12 blank-protocol: agora preenchido também pelo caminho
    /// de agrupamento simples e pelo segmentador, não só por
    /// `category_levels`/`matrix_rows`): chave TIPADA de cada categoria
    /// (`null` para o membro em branco, nunca a string sentinela), alinhada
    /// com `categories`. Cada entrada é um vetor de 1 chave (agrupamento
    /// simples/segmentador) ou N chaves (um nível de drill por posição).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub category_keys: Vec<Vec<JsonValue>>,
    /// v0.12 blank-protocol: chave TIPADA de cada série de LEGENDA (`null`
    /// para o membro em branco), alinhada com `series`. Vazio quando o
    /// visual não tem `legend_field` (uma série por campo de valor).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub legend_keys: Vec<JsonValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matrix: Option<NativeMatrixResult>,
}

pub fn execute_visual_query(
    model: &DaxModel,
    req: &NativeVisualQueryRequest,
) -> Result<NativeVisualQueryResult, String> {
    execute_visual_query_with_conn(model, req, None)
}

/// v0.11 Frente A: like `execute_visual_query`, but when `conn` is given and
/// `VETROBI_PUSHDOWN` isn't `"0"`, first tries to translate the request into
/// DuckDB SQL (see `dax::pushdown`). Any rejection (unsupported shape) or SQL
/// error falls back to this function's normal DAX-engine path unchanged —
/// pushdown never turns a working query into a hard error, only a slower one.
pub fn execute_visual_query_with_conn(
    model: &DaxModel,
    req: &NativeVisualQueryRequest,
    conn: Option<&duckdb::Connection>,
) -> Result<NativeVisualQueryResult, String> {
    let t0 = Instant::now();
    let agg = req.aggregation.as_deref().unwrap_or("SUM");

    let mut result = if let Some(conn) = conn {
        if crate::dax::pushdown::pushdown_enabled() {
            match crate::dax::pushdown::try_pushdown(model, conn, req, agg, t0) {
                Ok(result) => Ok(result),
                Err(reason) => {
                    eprintln!(
                        "pushdown: fallback para o motor DAX (visual '{}'): {}",
                        req.visual_id, reason
                    );
                    execute_visual_query_dax(model, req, t0)
                }
            }
        } else {
            execute_visual_query_dax(model, req, t0)
        }
    } else {
        execute_visual_query_dax(model, req, t0)
    }?;

    // v0.11 Rodada 2, Frente E: evaluated last, over whatever categories/series
    // the chosen path (pushdown or DAX engine) produced — see
    // `dax::visual_calcs::formula::apply_to_result`.
    if !req.visual_calculations.is_empty() {
        crate::dax::visual_calcs::formula::apply_to_result(&req.visual_calculations, &mut result)?;
    }
    Ok(result)
}

fn execute_visual_query_dax(
    model: &DaxModel,
    req: &NativeVisualQueryRequest,
    t0: Instant,
) -> Result<NativeVisualQueryResult, String> {
    let agg = req.aggregation.as_deref().unwrap_or("SUM");
    let base_ctx = build_query_context(model, req);

    // 1. Card, KPI, or Gauge
    if matches!(req.visual_type.as_str(), "card" | "kpi" | "gauge") {
        let y_field = req.y_axis_fields.first().map(String::as_str).unwrap_or("");
        let summary = if y_field.is_empty() {
            0.0
        } else {
            eval_field_value(model, &base_ctx, &req.table_id, y_field, agg)
        };
        return Ok(NativeVisualQueryResult {
            categories: vec![y_field.to_string()],
            series: vec![NativeVisualSeries {
                name: y_field.to_string(),
                data: vec![Some(summary)],
            }],
            summary_value: Some(summary),
            query_time_ms: (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0,
            engine: "rust-native".to_string(),
            category_keys: Vec::new(),
            legend_keys: Vec::new(),
            matrix: None,
        });
    }

    // 2. Multi-card or measure-only visuals (no x-axis category)
    if req.visual_type == "multi-card"
        || (req.x_axis_field.is_none()
            && !req.y_axis_fields.is_empty()
            && !matches!(req.visual_type.as_str(), "slicer" | "table" | "action-button" | "textbox"))
    {
        let mut categories = Vec::with_capacity(req.y_axis_fields.len());
        let mut vals = Vec::with_capacity(req.y_axis_fields.len());
        for yf in &req.y_axis_fields {
            let clean = yf.trim().trim_start_matches('Σ').trim();
            categories.push(clean.to_string());
            vals.push(eval_field_value(model, &base_ctx, &req.table_id, clean, agg));
        }
        let summary = vals.first().copied();
        return Ok(NativeVisualQueryResult {
            categories,
            series: vec![NativeVisualSeries {
                name: "Valores".to_string(),
                data: vals.into_iter().map(Some).collect(),
            }],
            summary_value: summary,
            query_time_ms: (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0,
            engine: "rust-native".to_string(),
            category_keys: Vec::new(),
            legend_keys: Vec::new(),
            matrix: None,
        });
    }

    // 3. Slicer (exclude slicer's own column filter so all options stay visible)
    if req.visual_type == "slicer" {
        let raw_col = req.x_axis_field.as_deref().unwrap_or("");
        let (slicer_tbl_name, slicer_col) = resolve_table_and_col(model, &req.table_id, raw_col);
        let remaining_filters: Vec<NativeFilterInput> = req
            .filters
            .iter()
            .filter(|f| {
                !(f.table_id.eq_ignore_ascii_case(&slicer_tbl_name)
                    && f.column.eq_ignore_ascii_case(&slicer_col))
            })
            .cloned()
            .collect();
        let slicer_ctx = build_filter_context(&remaining_filters, model);
        // v0.12 blank-protocol: reusa `collect_sorted_entries` (em vez de um
        // `BTreeSet<String>` à parte) para que o segmentador também ganhe o
        // bucket do membro em branco (órfão/linha BLANK da dimensão) com a
        // chave TIPADA (`null`), em vez de nunca mostrá-lo e nunca poder
        // filtrar por ele — mesma fonte de verdade do gráfico/legenda.
        let entries = collect_sorted_entries(model, &slicer_tbl_name, &slicer_col, &slicer_ctx, true);
        let cat_vec: Vec<String> = entries.iter().map(|(label, _, _)| label.clone()).collect();
        let cat_keys: Vec<Vec<JsonValue>> = entries.iter().map(|(_, _, k)| vec![k.clone()]).collect();
        let ones = vec![Some(1.0); cat_vec.len()];
        return Ok(NativeVisualQueryResult {
            categories: cat_vec,
            series: vec![NativeVisualSeries {
                name: slicer_col,
                data: ones,
            }],
            summary_value: None,
            query_time_ms: (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0,
            engine: "rust-native".to_string(),
            category_keys: cat_keys,
            legend_keys: Vec::new(),
            matrix: None,
        });
    }

    // 4a. Frente G: matriz com N níveis (subtotal por nível avaliado pelo motor)
    if !req.matrix_rows.is_empty() {
        let mut res = execute_matrix_query(model, req, &base_ctx, agg, t0);
        // v0.11 Frente I: gancho mínimo — toda a lógica de N níveis nas colunas
        // (árvore, subtotal por nível e a interseção linha×coluna) mora em
        // `matrix_columns.rs`; aqui só decide SE ela roda.
        if !req.matrix_columns.is_empty() {
            crate::dax::matrix_columns::pivot_matrix_columns(model, req, &base_ctx, agg, &mut res);
        }
        return Ok(res);
    }

    // 4b. Frente G: eixo por níveis (drill / expandir todos os níveis / hierarquia de data)
    if !req.category_levels.is_empty() {
        return Ok(execute_levels_query(model, req, &base_ctx, agg, t0));
    }

    // 4. Grouped visuals & matrix
    let raw_cat = req.x_axis_field.as_deref().unwrap_or("");
    let (cat_tbl_name, cat_col) = resolve_table_and_col(model, &req.table_id, raw_cat);

    if let Some(leg_raw) = req.legend_field.as_ref().filter(|s| !s.trim().is_empty()) {
        // v0.12 Frente B: computed here (not above, unconditionally) — see
        // the perf note on the fast-path `else` branch below for why.
        let cat_entries = collect_sorted_entries(model, &cat_tbl_name, &cat_col, &base_ctx, true);
        let (leg_tbl_name, leg_col) = resolve_table_and_col(model, &req.table_id, leg_raw);
        let leg_entries = collect_sorted_entries(model, &leg_tbl_name, &leg_col, &base_ctx, false);
        let primary_y = req.y_axis_fields.first().map(String::as_str).unwrap_or("");

        // Evaluate each (cat, leg) cell via eval_field_opt; keep only rows where at
        // least one cell is non-blank, and columns that have data on kept rows.
        let mut grid: Vec<Vec<Option<f64>>> = Vec::with_capacity(cat_entries.len());
        let mut kept_cats: Vec<String> = Vec::with_capacity(cat_entries.len());
        let mut kept_cat_keys: Vec<JsonValue> = Vec::with_capacity(cat_entries.len());
        for (cat_label, cat_key, cat_json_key) in &cat_entries {
            let mut row_vals = Vec::with_capacity(leg_entries.len());
            for (_, leg_key, _) in &leg_entries {
                let mut cell_ctx = base_ctx.clone();
                let mut s1 = HashSet::new();
                s1.insert(cat_key.clone());
                cell_ctx.set_column_filter(&cat_tbl_name, &cat_col, s1);
                let mut s2 = HashSet::new();
                s2.insert(leg_key.clone());
                cell_ctx.set_column_filter(&leg_tbl_name, &leg_col, s2);
                let val = if primary_y.is_empty() {
                    None
                } else {
                    eval_field_opt(model, &cell_ctx, &req.table_id, primary_y, agg)
                };
                row_vals.push(val);
            }
            if row_vals.iter().any(Option::is_some) {
                kept_cats.push(cat_label.clone());
                kept_cat_keys.push(cat_json_key.clone());
                grid.push(row_vals);
            }
        }

        let mut out_series = Vec::with_capacity(leg_entries.len());
        let mut kept_leg_keys: Vec<JsonValue> = Vec::with_capacity(leg_entries.len());
        for (l_idx, (leg_label, _, leg_json_key)) in leg_entries.iter().enumerate() {
            let data: Vec<Option<f64>> = grid.iter().map(|r| r[l_idx]).collect();
            if data.iter().any(Option::is_some) {
                out_series.push(NativeVisualSeries {
                    name: leg_label.clone(),
                    data,
                });
                kept_leg_keys.push(leg_json_key.clone());
            }
        }
        return Ok(NativeVisualQueryResult {
            categories: kept_cats,
            series: out_series,
            summary_value: None,
            query_time_ms: (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0,
            engine: "rust-native".to_string(),
            category_keys: kept_cat_keys.into_iter().map(|k| vec![k]).collect(),
            legend_keys: kept_leg_keys,
            matrix: None,
        });
    }

    // Standard multi-measure or single-measure grouped series
    let y_names: Vec<String> = req
        .y_axis_fields
        .iter()
        .map(|yf| yf.trim().trim_start_matches('Σ').trim().to_string())
        .collect();
    let (kept_cats, kept_cat_keys, grid) = if let Some(fast) =
        try_vectorized_group_agg(model, &base_ctx, &cat_tbl_name, &cat_col, &y_names, &req.table_id, agg)
    {
        fast
    } else if let Some(fast) =
        try_vectorized_star_group_agg(model, &base_ctx, &cat_tbl_name, &cat_col, &y_names, &req.table_id, agg)
    {
        fast
    } else {
        // v0.12 Frente B: `cat_entries` (and its `relationship_orphans_exist`
        // scan of the FACT table, O(fact rows)) is only computed HERE, in
        // the slow fallback that actually needs it — not unconditionally
        // before the fast-path attempts above, which would pay that scan
        // even on the common star-schema path that never looks at it
        // (measured ~10% regression on the 1M-row release bench before
        // this was made lazy).
        let cat_entries = collect_sorted_entries(model, &cat_tbl_name, &cat_col, &base_ctx, true);
        let mut kept_cats: Vec<String> = Vec::with_capacity(cat_entries.len());
        let mut kept_cat_keys: Vec<JsonValue> = Vec::with_capacity(cat_entries.len());
        let mut grid: Vec<Vec<Option<f64>>> = Vec::with_capacity(cat_entries.len());
        for (cat_label, cat_key, cat_json_key) in &cat_entries {
            let mut cctx = base_ctx.clone();
            let mut s = HashSet::new();
            s.insert(cat_key.clone());
            cctx.set_column_filter(&cat_tbl_name, &cat_col, s);
            let row_vals: Vec<Option<f64>> = y_names
                .iter()
                .map(|clean_y| eval_field_opt(model, &cctx, &req.table_id, clean_y, agg))
                .collect();
            if row_vals.iter().any(Option::is_some) {
                kept_cats.push(cat_label.clone());
                kept_cat_keys.push(cat_json_key.clone());
                grid.push(row_vals);
            }
        }
        (kept_cats, kept_cat_keys, grid)
    };

    let mut out_series = Vec::with_capacity(y_names.len());
    for (y_idx, clean_y) in y_names.into_iter().enumerate() {
        out_series.push(NativeVisualSeries {
            name: clean_y,
            data: grid.iter().map(|r| r[y_idx]).collect(),
        });
    }

    Ok(NativeVisualQueryResult {
        categories: kept_cats,
        series: out_series,
        summary_value: None,
        query_time_ms: (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0,
        engine: "rust-native".to_string(),
        category_keys: kept_cat_keys.into_iter().map(|k| vec![k]).collect(),
        legend_keys: Vec::new(),
        matrix: None,
    })
}

// ---------------------------------------------------------------------------
// v0.10 Frente G: drill-down (caminho de drill, hierarquia de datas, expandir
// todos os níveis) e matriz com N níveis. Toda medida é avaliada pelo motor no
// contexto de filtro do nó/categoria; nada é somado a partir dos filhos.
// ---------------------------------------------------------------------------

/// Valor impossível usado quando o caminho de drill não casa com nada (um
/// filtro com conjunto vazio seria ignorado por `build_filter_context`).
const NO_MATCH_SENTINEL: &str = "\u{0}__vetrobi_drill_no_match__";

/// Parte de uma data (via `functions::serial_to_civil`, o mesmo cálculo de
/// YEAR/MONTH/DAY do motor): ano, trimestre 1-4, mês 1-12 ou dia 1-31.
fn date_part_of(v: &DaxValue, part: &str) -> Option<i64> {
    let serial = v.as_date_serial()?;
    if !serial.is_finite() {
        return None;
    }
    let (y, m, d) = functions::serial_to_civil(serial);
    Some(match part.to_ascii_lowercase().as_str() {
        "year" => y as i64,
        "quarter" => (m as i64 - 1) / 3 + 1,
        "month" => m as i64,
        "day" => d as i64,
        _ => return None,
    })
}

fn canonical_table(model: &DaxModel, t: &str) -> String {
    model
        .get_table(t)
        .map(|x| x.name.to_lowercase())
        .unwrap_or_else(|| t.to_lowercase())
}

/// Valores concretos da coluna que um passo do caminho de drill seleciona.
fn drill_filter_values(model: &DaxModel, tbl_name: &str, col: &str, df: &NativeDrillFilter) -> Vec<JsonValue> {
    let Some(part) = df.date_part.as_deref() else {
        return vec![df.value.clone()];
    };
    let Some(want) = df.value.as_f64().map(|f| f.round() as i64) else {
        return Vec::new();
    };
    let Some(tbl) = model.get_table(tbl_name) else {
        return Vec::new();
    };
    let Some(cidx) = tbl.get_col_idx(col) else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for r in &tbl.rows {
        let v = &r[cidx];
        if date_part_of(v, part) == Some(want) && seen.insert(v.value_key()) {
            out.push(v.to_json());
        }
    }
    out
}

/// Acrescenta um filtro do caminho de drill. Se já existe filtro na mesma
/// coluna (segmentador, filtro de página...), os dois se intersectam em vez
/// de um sobrescrever o outro dentro de `build_filter_context`.
fn merge_drill_filter(model: &DaxModel, filters: &mut Vec<NativeFilterInput>, new: NativeFilterInput) {
    let col_type = model
        .get_table(&new.table_id)
        .and_then(|t| t.get_col_idx(&new.column).and_then(|i| t.col_types.get(i).copied()));
    let key = |v: &JsonValue| DaxValue::from_json_as(v, col_type).value_key();
    let target_tbl = canonical_table(model, &new.table_id);
    let mut values = new.values;
    let existing = filters
        .iter()
        .rposition(|f| canonical_table(model, &f.table_id) == target_tbl && f.column.eq_ignore_ascii_case(&new.column));
    if let Some(idx) = existing.filter(|&i| !filters[i].values.is_empty()) {
        let allowed: HashSet<ValueKey> = filters[idx].values.iter().map(key).collect();
        values.retain(|v| allowed.contains(&key(v)));
    }
    if values.is_empty() {
        values.push(JsonValue::String(NO_MATCH_SENTINEL.to_string()));
    }
    match existing {
        Some(idx) => filters[idx].values = values,
        None => filters.push(NativeFilterInput {
            table_id: new.table_id,
            column: new.column,
            values,
         ..Default::default() }),
    }
}

/// Contexto de filtro da consulta: filtros do relatório/página/visual mais o
/// caminho de drill, tudo pelo `build_filter_context` (inclusive a sombra do
/// ALLSELECTED, que assim também respeita o drill, como no Power BI).
pub(crate) fn build_query_context(model: &DaxModel, req: &NativeVisualQueryRequest) -> FilterContext {
    if req.drill_filters.is_empty() {
        return build_filter_context(&req.filters, model);
    }
    let mut filters = req.filters.clone();
    for df in &req.drill_filters {
        let (tbl_name, col) = resolve_table_and_col(model, &req.table_id, &df.field);
        let values = drill_filter_values(model, &tbl_name, &col, df);
        merge_drill_filter(
            model,
            &mut filters,
            NativeFilterInput {
                table_id: tbl_name,
                column: col,
                values,
             ..Default::default() },
        );
    }
    build_filter_context(&filters, model)
}

#[cfg(test)]
use crate::dax::{DaxMeasureInput, DaxModelSyncPayload, DaxRelationshipInput, DaxTableInput};

#[cfg(test)]
pub(crate) fn sample_model() -> DaxModel {
    let mut model = DaxModel::new();
    let make_row = |cat: &str, val: f64| {
        let mut m = serde_json::Map::new();
        m.insert("Categoria".into(), serde_json::Value::String(cat.into()));
        m.insert("Valor".into(), serde_json::json!(val));
        m
    };
    model.sync_from_payload(DaxModelSyncPayload { functions: vec![],
        tables: vec![DaxTableInput { calculation_group: None,  column_format_strings: Default::default(), duckdb_table: None,
            name: "fVendas".into(),
            columns: vec!["Categoria".into(), "Valor".into()],
            rows: vec![
                make_row("A", 100.0),
                make_row("A", 50.0),
                make_row("B", 200.0),
            ],
            column_types: vec![],
            sort_by_columns: Default::default(), is_calculated: false, expression: None, calculated_columns: ::std::collections::HashMap::new() 
        }],
        relationships: Vec::<DaxRelationshipInput>::new(),
        measures: vec![
            DaxMeasureInput { name: "Receita".into(),
                table_name: "fVendas".into(),
                formula: "SUM(fVendas[Valor])".into(), format_string: None },
            DaxMeasureInput { name: "Qtd".into(),
                table_name: "fVendas".into(),
                formula: "COUNTROWS(fVendas)".into(), format_string: None },
        ],
    });
    model
}

#[cfg(test)]
#[path = "tests_drill.rs"]
mod drill_tests;

#[cfg(test)]
#[path = "query_planner_star_bench.rs"]
mod star_bench;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_native_query_planner_card_multicard_slicer_and_grouped() {
        let model = sample_model();

        // Card
        let card_res = execute_visual_query(
            &model,
            &NativeVisualQueryRequest {
                visual_id: "c1".into(),
                visual_type: "card".into(),
                table_id: "fVendas".into(),
                x_axis_field: None,
                legend_field: None,
                y_axis_fields: vec!["Receita".into()],
                aggregation: Some("NONE".into()),
                filters: vec![],
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(card_res.summary_value, Some(350.0));
        assert_eq!(card_res.engine, "rust-native");

        // Multi-card
        let mc_res = execute_visual_query(
            &model,
            &NativeVisualQueryRequest {
                visual_id: "mc1".into(),
                visual_type: "multi-card".into(),
                table_id: "fVendas".into(),
                x_axis_field: None,
                legend_field: None,
                y_axis_fields: vec!["Receita".into(), "Qtd".into()],
                aggregation: Some("NONE".into()),
                filters: vec![],
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(mc_res.categories, vec!["Receita", "Qtd"]);
        assert_eq!(mc_res.series[0].data, vec![Some(350.0), Some(3.0)]);

        // Slicer keeps all options even when filtered on its own column
        let sl_res = execute_visual_query(
            &model,
            &NativeVisualQueryRequest {
                visual_id: "sl1".into(),
                visual_type: "slicer".into(),
                table_id: "fVendas".into(),
                x_axis_field: Some("Categoria".into()),
                legend_field: None,
                y_axis_fields: vec![],
                aggregation: None,
                filters: vec![NativeFilterInput {
                    table_id: "fVendas".into(),
                    column: "Categoria".into(),
                    values: vec![serde_json::json!("A")],
                 ..Default::default() }],
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(sl_res.categories, vec!["A", "B"]);

        // Grouped column / matrix
        let col_res = execute_visual_query(
            &model,
            &NativeVisualQueryRequest {
                visual_id: "g1".into(),
                visual_type: "column".into(),
                table_id: "fVendas".into(),
                x_axis_field: Some("Categoria".into()),
                legend_field: None,
                y_axis_fields: vec!["Receita".into()],
                aggregation: Some("NONE".into()),
                filters: vec![],
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(col_res.categories, vec!["A", "B"]);
        assert_eq!(col_res.series[0].data, vec![Some(150.0), Some(200.0)]);
    }

    #[test]
    fn test_native_visual_query_applies_runningsum_visual_calculation() {
        let model = sample_model();
        let res = execute_visual_query(
            &model,
            &NativeVisualQueryRequest {
                visual_id: "vc1".into(),
                visual_type: "bar".into(),
                table_id: "fVendas".into(),
                x_axis_field: Some("Categoria".into()),
                y_axis_fields: vec!["Receita".into()],
                aggregation: Some("SUM".into()),
                visual_calculations: vec![crate::dax::visual_calcs::formula::NativeVisualCalcRequest {
                    name: "Acumulado".into(),
                    formula: "RUNNINGSUM([Receita])".into(),
                }],
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(res.categories, vec!["A", "B"]);
        let receita = res.series.iter().find(|s| s.name == "Receita").unwrap();
        let acumulado = res.series.iter().find(|s| s.name == "Acumulado").unwrap();
        // A=150, B=200 -> acumulado 150, 350 (hand-derived).
        assert_eq!(receita.data, vec![Some(150.0), Some(200.0)]);
        assert_eq!(acumulado.data, vec![Some(150.0), Some(350.0)]);
    }

    #[test]
    fn test_native_visual_query_unknown_visual_calc_column_errors_clearly() {
        let model = sample_model();
        let err = execute_visual_query(
            &model,
            &NativeVisualQueryRequest {
                visual_id: "vc2".into(),
                visual_type: "bar".into(),
                table_id: "fVendas".into(),
                x_axis_field: Some("Categoria".into()),
                y_axis_fields: vec!["Receita".into()],
                aggregation: Some("SUM".into()),
                visual_calculations: vec![crate::dax::visual_calcs::formula::NativeVisualCalcRequest {
                    name: "Ruim".into(),
                    formula: "RUNNINGSUM([NaoExiste])".into(),
                }],
                ..Default::default()
            },
        )
        .unwrap_err();
        assert!(err.contains("Ruim"), "erro inesperado: {err}");
    }

}
