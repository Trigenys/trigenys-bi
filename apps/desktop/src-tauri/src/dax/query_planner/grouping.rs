// v0.12 Rodada 3, Frente G: dividido de `query_planner.rs` (refatoracao pura; so moveu codigo).

use crate::dax::{DaxModel, FilterContext, ValueKey};
use serde_json::Value as JsonValue;
use std::collections::{HashMap, HashSet};
use super::{date_part_of, NativeGroupLevel, NativeVisualQueryRequest};

pub(crate) fn cmp_json_for_sort(a: &JsonValue, b: &JsonValue) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    match (a.as_f64(), b.as_f64()) {
        (Some(x), Some(y)) => x.partial_cmp(&y).unwrap_or(Ordering::Equal),
        _ => a
            .as_str()
            .unwrap_or_default()
            .cmp(b.as_str().unwrap_or_default()),
    }
}

pub(crate) fn resolve_table_and_col(model: &DaxModel, default_table: &str, raw_field: &str) -> (String, String) {
    let clean = raw_field.trim();
    if let Some((t, c)) = clean.split_once('.') {
        if model.get_table(t).is_some() {
            return (t.trim().to_string(), c.trim().to_string());
        }
    }
    if let Some(tbl) = model.get_table(default_table) {
        if tbl.get_col_idx(clean).is_some() {
            return (tbl.name.clone(), clean.to_string());
        }
    }
    for tbl in model.tables.values() {
        if tbl.get_col_idx(clean).is_some() {
            return (tbl.name.clone(), clean.to_string());
        }
    }
    (default_table.to_string(), clean.to_string())
}

pub(crate) fn eval_field_value(
    model: &DaxModel,
    ctx: &FilterContext,
    default_table: &str,
    field_name: &str,
    agg: &str,
) -> f64 {
    eval_field_opt(model, ctx, default_table, field_name, agg).unwrap_or(0.0)
}

/// Like `eval_field_value`, but `None` when the result is BLANK (a measure
/// returning BLANK, or an implicit aggregation over no non-blank cells), so
/// grouped queries can drop rows with no data, as Power BI does.
pub(crate) fn eval_field_opt(
    model: &DaxModel,
    ctx: &FilterContext,
    default_table: &str,
    field_name: &str,
    agg: &str,
) -> Option<f64> {
    let clean_name = field_name.trim().trim_start_matches('Σ').trim();
    if model.get_measure(clean_name).is_some() {
        return model
            .evaluate_dax(&format!("[{}]", clean_name), ctx)
            .ok()
            .filter(|v| !v.is_blank())
            .and_then(|v| v.as_f64());
    }

    let (tbl_name, col_name) = resolve_table_and_col(model, default_table, clean_name);
    let tbl = model.get_table(&tbl_name)?;
    let cidx = tbl.get_col_idx(&col_name)?;
    let visible = model.get_visible_row_indices(&tbl.name, ctx);

    let non_zero = |n: f64| if n == 0.0 { None } else { Some(n) };
    match agg.to_uppercase().as_str() {
        "COUNT" => non_zero(visible.iter().filter(|&&i| !tbl.rows[i][cidx].is_blank()).count() as f64),
        // v0.11 Frente H (item e; fix(dax)): DISTINCTCOUNT counts a stored
        // BLANK as one of its distinct values (dax.guide: "DISTINCTCOUNT
        // counts a blank value in the column as one of the values"), unlike
        // plain `COUNT(DISTINCT ...)` SQL semantics. This implicit-visual-
        // aggregation path used to filter blanks out before counting,
        // undercounting by one whenever the column has at least one blank
        // cell among non-blank ones.
        "DISTINCTCOUNT" => non_zero(
            visible
                .iter()
                .map(|&i| tbl.rows[i][cidx].canonical_key())
                .collect::<HashSet<_>>()
                .len() as f64,
        ),
        _ => {
            let nums: Vec<f64> = visible
                .iter()
                .filter_map(|&i| {
                    let v = &tbl.rows[i][cidx];
                    if v.is_blank() {
                        None
                    } else {
                        v.as_f64()
                    }
                })
                .collect();
            if nums.is_empty() {
                return None;
            }
            Some(match agg.to_uppercase().as_str() {
                "AVG" | "AVERAGE" => nums.iter().sum::<f64>() / nums.len() as f64,
                "MIN" => nums.iter().copied().fold(f64::INFINITY, f64::min),
                "MAX" => nums.iter().copied().fold(f64::NEG_INFINITY, f64::max),
                _ => nums.iter().sum(),
            })
        }
    }
}

pub(crate) fn row_sort_key_opt(tbl: &crate::dax::DaxTableData, col_idx: usize, r_idx: usize) -> Option<ValueKey> {
    let sb_idx = tbl.sort_by_col_idx(col_idx)?;
    let sv = &tbl.rows[r_idx][sb_idx];
    if sv.is_blank() {
        None
    } else {
        Some(sv.value_key())
    }
}

/// v0.12 Frente B: true when some active, single-direction relationship
/// pointing AT `dim_name` has at least one visible fact row (under `ctx`,
/// the base context the category column hasn't been restricted in yet)
/// whose key matches NO row of `dim_name` at all — a genuine orphan, per
/// SQLBI "Handling blank rows in Power BI" / dax.guide "invalid
/// relationships": these rows are summed into the dimension's blank member,
/// not dropped.
pub(crate) fn relationship_orphans_exist(model: &DaxModel, ctx: &FilterContext, dim_name: &str) -> bool {
    let Some(dim_tbl) = model.get_table(dim_name) else {
        return false;
    };
    model.relationships.iter().any(|rel| {
        if !rel.is_active || rel.cross_filter_direction.eq_ignore_ascii_case("both") {
            return false;
        }
        if !rel.to_table.eq_ignore_ascii_case(&dim_tbl.name) {
            return false;
        }
        let Some(dim_key_cidx) = dim_tbl.get_col_idx(&rel.to_column) else {
            return false;
        };
        let Some(fact_tbl) = model.get_table(&rel.from_table) else {
            return false;
        };
        let Some(fk_cidx) = fact_tbl.get_col_idx(&rel.from_column) else {
            return false;
        };
        let dim_keys: HashSet<ValueKey> = dim_tbl.rows.iter().map(|r| r[dim_key_cidx].value_key()).collect();
        model
            .get_visible_row_indices(&fact_tbl.name, ctx)
            .into_iter()
            .any(|r| !dim_keys.contains(&fact_tbl.rows[r][fk_cidx].value_key()))
    })
}

pub(crate) fn collect_sorted_entries(
    model: &DaxModel,
    tbl_name: &str,
    col_name: &str,
    ctx: &FilterContext,
    keep_blank_as_sem_dados: bool,
) -> Vec<(String, ValueKey, JsonValue)> {
    let Some(tbl) = model.get_table(tbl_name) else {
        return Vec::new();
    };
    let Some(cidx) = tbl.get_col_idx(col_name) else {
        return Vec::new();
    };
    // v0.12 blank-protocol: grouped by the row's typed `ValueKey`, NEVER by
    // its display label. The old version grouped by label text, so a real
    // dimension value whose text happens to be "Sem dados" collided with
    // the blank-member bucket (also labelled "Sem dados") in the SAME
    // HashMap entry — one of the two silently disappeared, and whichever
    // survived filtered as BLANK on click. Grouping by `ValueKey` keeps
    // them as two distinct entries (blank's key is always `ValueKey::Blank`
    // / `JsonValue::Null`; a real "Sem dados" row's key is its own
    // case-folded text), which is also what `collect_groups` below already
    // does for the matrix/drill paths.
    let mut map: HashMap<ValueKey, (Option<ValueKey>, String, JsonValue)> = HashMap::new();
    let mut blank_present = false;
    for r_idx in model.get_visible_row_indices(&tbl.name, ctx) {
        let v = &tbl.rows[r_idx][cidx];
        let vkey = v.value_key();
        if vkey == ValueKey::Blank {
            if keep_blank_as_sem_dados {
                blank_present = true;
            }
            continue;
        }
        let sb_key = row_sort_key_opt(tbl, cidx, r_idx);
        let entry = map
            .entry(vkey.clone())
            .or_insert_with(|| (None, v.as_display_string(), v.to_json()));
        if entry.0.is_none() && sb_key.is_some() {
            entry.0 = sb_key;
        }
    }
    // v0.12 Frente B: no dimension row has a literal blank category value,
    // but an orphan fact row exists (a FK with no matching dimension row at
    // all) and the blank member itself isn't filtered out — synthesize the
    // "Sem dados" bucket so the orphan's value (now included by
    // `DaxModel::get_visible_row_indices`'s propagation fix) has a visible
    // home and the visual's total matches the unfiltered measure.
    if keep_blank_as_sem_dados
        && !blank_present
        && model.blank_member_visible(&tbl.name.to_lowercase(), ctx)
        && relationship_orphans_exist(model, ctx, &tbl.name)
    {
        blank_present = true;
    }
    let mut vec: Vec<(ValueKey, String, ValueKey, JsonValue)> = map
        .into_iter()
        .map(|(vkey, (sb_opt, label, jkey))| {
            let order_key = sb_opt.unwrap_or_else(|| vkey.clone());
            (order_key, label, vkey, jkey)
        })
        .collect();
    if blank_present {
        vec.push((ValueKey::Blank, "Sem dados".to_string(), ValueKey::Blank, JsonValue::Null));
    }
    vec.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    vec.into_iter().map(|(_, label, vkey, jkey)| (label, vkey, jkey)).collect()
}

/// v0.11 Frente I: `pub(crate)` para que `matrix_columns.rs` reutilize o mesmo
/// agrupamento de nível (sem reimplementar a enumeração de valores distintos).
pub(crate) struct LevelGroup {
    pub(crate) key: JsonValue,
    pub(crate) label: String,
    pub(crate) allowed: HashSet<ValueKey>,
}

/// Valores distintos de um nível visíveis em `ctx`, em ordem (chave tipada ou
/// `sortByColumn` configurada; partes de data em ordem numérica). Cada grupo
/// carrega o conjunto de valores brutos da coluna que ele representa.
pub(crate) fn collect_groups(
    model: &DaxModel,
    req: &NativeVisualQueryRequest,
    ctx: &FilterContext,
    level: &NativeGroupLevel,
) -> (String, String, Vec<LevelGroup>) {
    let (tbl_name, col) = resolve_table_and_col(model, &req.table_id, &level.field);
    let mut map: HashMap<ValueKey, (Option<ValueKey>, LevelGroup)> = HashMap::new();
    let Some(tbl) = model.get_table(&tbl_name) else {
        return (tbl_name, col, Vec::new());
    };
    let Some(cidx) = tbl.get_col_idx(&col) else {
        return (tbl.name.clone(), col, Vec::new());
    };
    for r_idx in model.get_visible_row_indices(&tbl.name, ctx) {
        let v = &tbl.rows[r_idx][cidx];
        let (group_key, sort_opt, key, label) = match level.date_part.as_deref() {
            Some(part) => match date_part_of(v, part) {
                Some(n) => {
                    let nk = ValueKey::Num(n.saturating_mul(1_000_000));
                    (nk.clone(), Some(nk), JsonValue::from(n), n.to_string())
                }
                None => (ValueKey::Blank, Some(ValueKey::Blank), JsonValue::Null, String::new()),
            },
            None => (
                v.value_key(),
                row_sort_key_opt(tbl, cidx, r_idx),
                v.to_json(),
                v.as_display_string(),
            ),
        };
        let entry = map.entry(group_key).or_insert_with(|| {
            (
                None,
                LevelGroup {
                    key,
                    label,
                    allowed: HashSet::new(),
                },
            )
        });
        if entry.0.is_none() && sort_opt.is_some() {
            entry.0 = sort_opt;
        }
        entry.1.allowed.insert(v.value_key());
    }
    let mut vec: Vec<(ValueKey, ValueKey, LevelGroup)> = map
        .into_iter()
        .map(|(gkey, (sb_opt, group))| {
            let order_key = sb_opt.unwrap_or_else(|| gkey.clone());
            (order_key, gkey, group)
        })
        .collect();
    vec.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    (tbl.name.clone(), col, vec.into_iter().map(|(_, _, g)| g).collect())
}

