// v0.12 Rodada 3, Frente G: dividido de `query_planner.rs` (refatoracao pura; so moveu codigo).

use super::grouping::{resolve_table_and_col, row_sort_key_opt};
use crate::dax::{DaxModel, FilterContext, ValueKey};
use serde_json::Value as JsonValue;
use std::collections::{HashMap, HashSet};

/// Result of a vectorized fast-path aggregation: (series names, legend
/// values, grouped rows of per-y-column aggregates).
type FastPathResult = Option<(Vec<String>, Vec<JsonValue>, Vec<Vec<Option<f64>>>)>;

/// v0.11 Frente G: single-pass vectorized group-by for the common shape of
/// `execute_visual_query_dax`'s "standard grouped series" branch — one
/// category column, one or more plain (non-measure) numeric columns, a
/// simple aggregation, all on the SAME table as the category, and NO
/// relationships in the model at all.
///
/// The generic path (kept as the fallback for every other shape — measures,
/// cross-table y fields, any relationship) calls `get_visible_row_indices`
/// once per distinct category value, and that function rebuilds a full
/// `Vec<bool>` mask for *every* table in the model on every call: with C
/// categories and N rows that's O(C·N) row visits. Profiling the 10M-row
/// `bench_pushdown_vs_dax_10_million_rows` bench (see `docs/RUST_ENGINE_2.md`
/// §5) showed this dominates the 16.7s query time — 100 categories × 10M
/// rows ≈ 1e9 row visits, matching the measured cost almost exactly.
///
/// With no relationships, filtering column X on table T is independent per
/// row, so one pass over the base table's own visible rows (computed ONCE),
/// bucketed by category value into typed accumulators, is exactly equivalent
/// to the per-category filtered aggregation — O(N) total instead of O(C·N).
/// Returns `None` (falls back to the generic path) for anything outside this
/// shape; never silently approximates.
pub(crate) fn try_vectorized_group_agg(
    model: &DaxModel,
    base_ctx: &FilterContext,
    cat_tbl_name: &str,
    cat_col: &str,
    y_names: &[String],
    req_table_id: &str,
    agg: &str,
) -> FastPathResult {
    // Relationship propagation can make a column filter on one table affect
    // visibility on another (or even loop back onto itself via a
    // bidirectional edge touching the same table through a different path).
    // Keeping this fast path to models with zero relationships sidesteps all
    // of that: correctness stays trivially provable instead of re-deriving
    // `get_visible_row_indices`'s propagation rules here.
    if !model.relationships.is_empty() {
        return None;
    }
    let agg_u = agg.to_ascii_uppercase();
    if !matches!(agg_u.as_str(), "SUM" | "COUNT" | "DISTINCTCOUNT" | "MIN" | "MAX" | "AVG" | "AVERAGE") {
        return None;
    }
    let tbl = model.get_table(cat_tbl_name)?;
    let cat_cidx = tbl.get_col_idx(cat_col)?;

    let mut y_cidx: Vec<usize> = Vec::with_capacity(y_names.len());
    for y in y_names {
        if model.get_measure(y).is_some() {
            return None;
        }
        let (y_tbl, y_col) = resolve_table_and_col(model, req_table_id, y);
        if !y_tbl.eq_ignore_ascii_case(cat_tbl_name) {
            return None;
        }
        y_cidx.push(tbl.get_col_idx(&y_col)?);
    }
    let n_y = y_cidx.len();

    #[derive(Clone)]
    struct Acc {
        sum: f64,
        count: u64,
        min: f64,
        max: f64,
        distinct: HashSet<ValueKey>,
    }
    impl Default for Acc {
        fn default() -> Self {
            Acc { sum: 0.0, count: 0, min: f64::INFINITY, max: f64::NEG_INFINITY, distinct: HashSet::new() }
        }
    }

    let visible = model.get_visible_row_indices(&tbl.name, base_ctx);
    let mut groups: HashMap<ValueKey, usize> = HashMap::new();
    let mut labels: Vec<String> = Vec::new();
    let mut typed_keys: Vec<JsonValue> = Vec::new();
    let mut sort_keys: Vec<ValueKey> = Vec::new();
    let mut accs: Vec<Vec<Acc>> = Vec::new();

    for r_idx in visible {
        let catv = &tbl.rows[r_idx][cat_cidx];
        let key = catv.value_key();
        let gidx = *groups.entry(key.clone()).or_insert_with(|| {
            let idx = labels.len();
            let disp = catv.as_display_string();
            labels.push(if disp.is_empty() { "Sem dados".to_string() } else { disp });
            // v0.12 blank-protocol: the TYPED key alongside the label —
            // `null` only when the category's own `ValueKey` is BLANK,
            // never inferred from the "Sem dados" text (a real category
            // whose text happens to BE "Sem dados" keeps its own
            // `ValueKey`/typed value here, a distinct group from any
            // blank row — see `collect_sorted_entries` for the same fix).
            typed_keys.push(if key == ValueKey::Blank { JsonValue::Null } else { catv.to_json() });
            sort_keys.push(row_sort_key_opt(tbl, cat_cidx, r_idx).unwrap_or_else(|| key.clone()));
            accs.push(vec![Acc::default(); n_y]);
            idx
        });
        let row_accs = &mut accs[gidx];
        for (yi, &cidx) in y_cidx.iter().enumerate() {
            let v = &tbl.rows[r_idx][cidx];
            // DISTINCTCOUNT counts BLANK as one distinct value, like Power BI
            // and the generic path (`eval_field_opt`, v0.11 Frente H item e).
            if agg_u == "DISTINCTCOUNT" {
                row_accs[yi].distinct.insert(v.value_key());
                continue;
            }
            if v.is_blank() {
                continue;
            }
            match agg_u.as_str() {
                "COUNT" => row_accs[yi].count += 1,
                "DISTINCTCOUNT" => {
                    row_accs[yi].distinct.insert(v.value_key());
                }
                _ => {
                    if let Some(n) = v.as_f64() {
                        let a = &mut row_accs[yi];
                        a.sum += n;
                        a.count += 1;
                        if n < a.min {
                            a.min = n;
                        }
                        if n > a.max {
                            a.max = n;
                        }
                    }
                }
            }
        }
    }

    let mut order: Vec<usize> = (0..labels.len()).collect();
    order.sort_by(|&a, &b| sort_keys[a].cmp(&sort_keys[b]).then_with(|| labels[a].cmp(&labels[b])));

    let mut out_cats = Vec::with_capacity(order.len());
    let mut out_keys = Vec::with_capacity(order.len());
    let mut grid: Vec<Vec<Option<f64>>> = Vec::with_capacity(order.len());
    for gi in order {
        let row: Vec<Option<f64>> = accs[gi]
            .iter()
            .map(|a| match agg_u.as_str() {
                "COUNT" => (a.count > 0).then_some(a.count as f64),
                "DISTINCTCOUNT" => (!a.distinct.is_empty()).then_some(a.distinct.len() as f64),
                "AVG" | "AVERAGE" => (a.count > 0).then_some(a.sum / a.count as f64),
                "MIN" => (a.count > 0).then_some(a.min),
                "MAX" => (a.count > 0).then_some(a.max),
                _ => (a.count > 0).then_some(a.sum),
            })
            .collect();
        if row.iter().any(Option::is_some) {
            out_cats.push(labels[gi].clone());
            out_keys.push(typed_keys[gi].clone());
            grid.push(row);
        }
    }
    Some((out_cats, out_keys, grid))
}

/// v0.11 Frente G (Rodada 2): the star-schema sibling of
/// `try_vectorized_group_agg` — category column on a DIMENSION, y-fields on
/// a FACT table related to it by a single active 1:N relationship (the
/// classic Power BI star: fact + dimensions, category coming from a
/// dimension). Still O(N) total instead of O(categorias·N): one pass over
/// the dimension's visible rows builds a `ValueKey -> dim row index` map,
/// then one pass over the fact's visible rows resolves each row's category
/// through its FK via that map (instead of calling
/// `get_visible_row_indices` once per distinct category).
///
/// Scope, kept deliberately narrow so correctness stays provable without
/// re-deriving `get_visible_row_indices`'s general N-relationship
/// propagation:
/// - The model has EXACTLY one relationship, period (no other dimension to
///   reason about).
/// - It is active, single-direction (`cross_filter_direction == "single"`;
///   "both" would also let the fact's own filters propagate back onto the
///   dimension, which this function doesn't attempt to reproduce), with the
///   category's table as the "to" (one) side and the y-fields' table as the
///   "from" (many) side.
/// - `base_ctx` carries no `rel_overrides` (USERELATIONSHIP/CROSSFILTER):
///   those would need the *effective* relationship state, not the static
///   one read here.
/// - y-fields are plain columns (not measures) on the fact table.
///
/// Semantics preserved (see `docs/RUST_ENGINE_2.md` §5 Rodada 2):
/// - Key matching uses the normalized `ValueKey` (`value_key()`), same as
///   every other filter/join comparison in this engine — not the raw
///   `DaxValue` or any string form.
/// - A BLANK FK matches a dimension row whose key column is itself BLANK
///   (both normalize to `ValueKey::Blank`); no special-casing needed, it
///   falls out of the hashmap lookup, and groups under THAT row's category
///   (not necessarily blank — the relationship key and the category column
///   can differ).
/// - An orphan fact row (FK matches no VISIBLE dimension row at all — no
///   key, blank or otherwise, equals it) sums into the dimension's
///   **blank member** ("Sem dados"), together with any dimension row that
///   has a genuinely BLANK *category* value — this is VertiPaq's real
///   behavior for an invalid/unmatched 1:N relationship key: the row isn't
///   dropped, it's attributed to the dimension's virtual blank row, so a
///   visual's total still matches the unfiltered measure (see SQLBI,
///   "Handling blank rows in Power BI" and "Propagate filters using the
///   blank row", and dax.guide's notes on `ALLNOBLANKROW`/invalid
///   relationships: "a blank row is added to the 'one' side of the
///   relationship... to accommodate for those rows"). `v0.12` Frente B:
///   corrects the OLD behavior this function used to have (silently
///   dropping the orphan) — see `docs/V012.md` item 1 and the differential
///   test `dax::pushdown::tests_differential::grouped_sum_matches_dax_with_blanks_blank_member_and_orphan_fk`,
///   updated alongside this change. Gated by
///   `DaxModel::blank_member_visible`: filtering the dimension to specific
///   named values (not including blank) also hides the orphan bucket, the
///   same way VertiPaq's blank row disappears from a slicer selection that
///   excludes "(Blank)".
/// - Filtering the dimension also drops any fact row whose matching dim row
///   got filtered out, for the same reason (it no longer appears in
///   `dim_key_to_row`) — this falls out for free because
///   `get_visible_row_indices(fact, ctx)` already excludes a fact row whose
///   key isn't among the FILTERED dimension's allowed keys whenever the
///   dimension itself carries a direct/range/tuple filter — see that
///   function's dimension->fact propagation step.
/// - Filters on EITHER table (direct column, range, or tuple) are honored
///   because both the dimension's and the fact's visible-row sets come
///   from the model's own `get_visible_row_indices`, not reimplemented here.
///
/// Returns `None` (falls back to the generic per-category loop) for
/// anything outside this shape; never silently approximates.
pub(crate) fn try_vectorized_star_group_agg(
    model: &DaxModel,
    base_ctx: &FilterContext,
    cat_tbl_name: &str,
    cat_col: &str,
    y_names: &[String],
    req_table_id: &str,
    agg: &str,
) -> FastPathResult {
    let agg_u = agg.to_ascii_uppercase();
    if !matches!(agg_u.as_str(), "SUM" | "COUNT" | "DISTINCTCOUNT" | "MIN" | "MAX" | "AVG" | "AVERAGE") {
        return None;
    }
    if !base_ctx.rel_overrides.is_empty() {
        return None;
    }
    if model.relationships.len() != 1 {
        return None;
    }
    let rel = &model.relationships[0];
    if !rel.is_active || !rel.cross_filter_direction.eq_ignore_ascii_case("single") {
        return None;
    }
    if !rel.to_table.eq_ignore_ascii_case(cat_tbl_name) {
        return None;
    }

    let dim_tbl = model.get_table(cat_tbl_name)?;
    let cat_cidx = dim_tbl.get_col_idx(cat_col)?;
    let dim_key_cidx = dim_tbl.get_col_idx(&rel.to_column)?;

    let fact_tbl = model.get_table(&rel.from_table)?;
    // Fact and category table must be distinct: that's the no-relationship
    // fast path's job (`try_vectorized_group_agg`), not this one.
    if fact_tbl.name.eq_ignore_ascii_case(&dim_tbl.name) {
        return None;
    }
    let fact_fk_cidx = fact_tbl.get_col_idx(&rel.from_column)?;

    let mut y_cidx: Vec<usize> = Vec::with_capacity(y_names.len());
    for y in y_names {
        if model.get_measure(y).is_some() {
            return None;
        }
        let (y_tbl, y_col) = resolve_table_and_col(model, req_table_id, y);
        if !y_tbl.eq_ignore_ascii_case(&fact_tbl.name) {
            return None;
        }
        y_cidx.push(fact_tbl.get_col_idx(&y_col)?);
    }
    let n_y = y_cidx.len();

    #[derive(Clone)]
    struct Acc {
        sum: f64,
        count: u64,
        min: f64,
        max: f64,
        distinct: HashSet<ValueKey>,
    }
    impl Default for Acc {
        fn default() -> Self {
            Acc { sum: 0.0, count: 0, min: f64::INFINITY, max: f64::NEG_INFINITY, distinct: HashSet::new() }
        }
    }

    // v0.12 Frente B: pulled out of the hot per-row loop and marked
    // `#[cold]` so the common case (no orphans — every star schema without
    // a data-quality problem) doesn't pay for building this tuple.
    #[cold]
    fn orphan_blank_group() -> (ValueKey, String, JsonValue, ValueKey) {
        (ValueKey::Blank, String::new(), JsonValue::Null, ValueKey::Blank)
    }

    // Pass 1: visible dimension rows -> key(relationship column) -> row index.
    let visible_dim = model.get_visible_row_indices(&dim_tbl.name, base_ctx);
    let mut dim_key_to_row: HashMap<ValueKey, usize> = HashMap::with_capacity(visible_dim.len());
    for r_idx in visible_dim {
        dim_key_to_row.insert(dim_tbl.rows[r_idx][dim_key_cidx].value_key(), r_idx);
    }

    // Pass 2: visible fact rows (already reflects both tables' filters and
    // the dimension->fact propagation step of `get_visible_row_indices`),
    // resolved to a category via the FK -> dim-row map above.
    let visible_fact = model.get_visible_row_indices(&fact_tbl.name, base_ctx);
    let mut groups: HashMap<ValueKey, usize> = HashMap::new();
    let mut labels: Vec<String> = Vec::new();
    let mut typed_keys: Vec<JsonValue> = Vec::new();
    let mut sort_keys: Vec<ValueKey> = Vec::new();
    let mut accs: Vec<Vec<Acc>> = Vec::new();

    for r_idx in visible_fact {
        let fk_key = fact_tbl.rows[r_idx][fact_fk_cidx].value_key();
        // v0.12 Frente B (paridade de agrupamento): uma chave de FK órfã
        // (não casa com NENHUMA linha visível da dimensão — um FK
        // literalmente BLANK que casa com uma linha cuja própria chave é
        // BLANK É um match real, cai no `if let` abaixo, não é órfão) soma
        // no membro em branco da dimensão (grupo "Sem dados"), a mesma
        // linha "(Em branco)" que o VertiPaq soma para relações 1:N com
        // chaves sem correspondência — ver SQLBI "Handling blank rows in
        // Power BI" / dax.guide "ALLNOBLANKROW"/"invalid relationships".
        // `get_visible_row_indices` já garante que esse fato só chega aqui
        // quando o membro em branco está visível (nenhum filtro na
        // dimensão o exclui); quando a dimensão É filtrada para valores
        // específicos, a propagação já o removeu de `visible_fact` antes
        // mesmo deste laço, então nenhum check extra é necessário aqui.
        //
        // Written as an `if let` (hot path first, orphan handled in a
        // `#[cold]` helper) rather than a `match` returning a tuple, so the
        // common "every FK matches a dimension row" case — the only one a
        // star schema without data-quality problems ever hits — compiles
        // to the exact same code as before this change (measured: a
        // `match` building a 3-tuple on both arms cost ~10% on the 1M-row
        // release bench, see this function's module-level perf note).
        let (group_key, disp, typed_key, sort_key);
        if let Some(&dr) = dim_key_to_row.get(&fk_key) {
            let v = &dim_tbl.rows[dr][cat_cidx];
            group_key = v.value_key();
            disp = v.as_display_string();
            // v0.12 blank-protocol: typed key is `null` only for a
            // literally-BLANK dim row's own `ValueKey`, never guessed from
            // the "Sem dados" display text — see `collect_sorted_entries`.
            typed_key = if group_key == ValueKey::Blank { JsonValue::Null } else { v.to_json() };
            sort_key = row_sort_key_opt(dim_tbl, cat_cidx, dr).unwrap_or_else(|| group_key.clone());
        } else {
            (group_key, disp, typed_key, sort_key) = orphan_blank_group();
        }

        let gidx = *groups.entry(group_key).or_insert_with(|| {
            let idx = labels.len();
            labels.push(if disp.is_empty() { "Sem dados".to_string() } else { disp });
            typed_keys.push(typed_key);
            sort_keys.push(sort_key);
            accs.push(vec![Acc::default(); n_y]);
            idx
        });
        let row_accs = &mut accs[gidx];
        for (yi, &cidx) in y_cidx.iter().enumerate() {
            let v = &fact_tbl.rows[r_idx][cidx];
            if agg_u == "DISTINCTCOUNT" {
                row_accs[yi].distinct.insert(v.value_key());
                continue;
            }
            if v.is_blank() {
                continue;
            }
            match agg_u.as_str() {
                "COUNT" => row_accs[yi].count += 1,
                _ => {
                    if let Some(n) = v.as_f64() {
                        let a = &mut row_accs[yi];
                        a.sum += n;
                        a.count += 1;
                        if n < a.min {
                            a.min = n;
                        }
                        if n > a.max {
                            a.max = n;
                        }
                    }
                }
            }
        }
    }

    let mut order: Vec<usize> = (0..labels.len()).collect();
    order.sort_by(|&a, &b| sort_keys[a].cmp(&sort_keys[b]).then_with(|| labels[a].cmp(&labels[b])));

    let mut out_cats = Vec::with_capacity(order.len());
    let mut out_keys = Vec::with_capacity(order.len());
    let mut grid: Vec<Vec<Option<f64>>> = Vec::with_capacity(order.len());
    for gi in order {
        let row: Vec<Option<f64>> = accs[gi]
            .iter()
            .map(|a| match agg_u.as_str() {
                "COUNT" => (a.count > 0).then_some(a.count as f64),
                "DISTINCTCOUNT" => (!a.distinct.is_empty()).then_some(a.distinct.len() as f64),
                "AVG" | "AVERAGE" => (a.count > 0).then_some(a.sum / a.count as f64),
                "MIN" => (a.count > 0).then_some(a.min),
                "MAX" => (a.count > 0).then_some(a.max),
                _ => (a.count > 0).then_some(a.sum),
            })
            .collect();
        if row.iter().any(Option::is_some) {
            out_cats.push(labels[gi].clone());
            out_keys.push(typed_keys[gi].clone());
            grid.push(row);
        }
    }
    Some((out_cats, out_keys, grid))
}

#[cfg(test)]
#[path = "fast_path_tests.rs"]
mod tests;
