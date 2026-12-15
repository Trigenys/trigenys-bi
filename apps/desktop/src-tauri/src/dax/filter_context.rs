//! v0.13 Rodada 2 (Frente F): extraído de `dax/mod.rs` (só MOVE, sem
//! mudar comportamento) — tipos de filtro (`ValueKey`, `ColumnType`,
//! `FilterContext`, `TupleFilter`, `RelOverride`) e a montagem do
//! contexto de filtro (`build_filter_context`, RLS). Re-exportado em
//! `dax::mod` (`pub use`) para manter todo call site existente
//! (`crate::dax::FilterContext` etc.) funcionando sem mudança.
use super::{DaxModel, DaxValue};
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Declared or inferred storage type for a model column. Drives how raw JSON
/// cell values are parsed into typed `DaxValue`s at sync time, and how
/// `NativeFilterInput` values (slicers/visual filters) are interpreted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColumnType {
    Text,
    Integer,
    Decimal,
    Currency,
    Date,
    Boolean,
}

impl ColumnType {
    pub fn from_str_opt(s: Option<&str>) -> Option<ColumnType> {
        match s?.trim().to_lowercase().as_str() {
            "text" => Some(ColumnType::Text),
            "number" => Some(ColumnType::Decimal), // refined to Integer/Decimal by content below
            "currency" => Some(ColumnType::Currency),
            "percentage" => Some(ColumnType::Decimal),
            "date" => Some(ColumnType::Date),
            "boolean" => Some(ColumnType::Boolean),
            _ => None,
        }
    }
}

/// A hashable, typed representation of a `DaxValue` used as a filter-set
/// member. Replaces the old `String`-keyed `canonical_key()` inside
/// `FilterContext` so that comparisons never allocate and so that values of
/// different underlying JSON shape (e.g. text "2024" vs number 2024) don't
/// collide unless DAX itself would consider them equal.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ValueKey {
    Blank,
    Bool(bool),
    /// Normalized numeric value (micros) so Integer/Decimal/Currency/Boolean
    /// values that are numerically equal share one key.
    Num(i64),
    /// DAX serial date*86400 (seconds since 1899-12-30), so a date column
    /// filtered by an ISO string matches a `DateTime` cell and vice versa.
    Date(i64),
    Text(String),
}

pub fn build_filter_context(filters: &[NativeFilterInput], model: &DaxModel) -> FilterContext {
    let mut ctx = FilterContext::default();
    for f in filters {
        let col_type = model
            .get_table(&f.table_id)
            .and_then(|t| t.get_col_idx(&f.column).map(|i| (t, i)))
            .and_then(|(t, i)| t.col_types.get(i).copied());
        // v0.11 Frente H (item h): `between` (range slicers, relative-date
        // windows) needs a [lo, hi] *range* test, not an IN-list of exactly
        // the two endpoints — see `FilterContext::range_filters`.
        if f.operator.as_deref() == Some("between") && f.values.len() >= 2 {
            let a = DaxValue::from_json_as(&f.values[0], col_type).value_key();
            let b = DaxValue::from_json_as(&f.values[1], col_type).value_key();
            let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
            ctx.set_range_filter(&f.table_id, &f.column, lo, hi);
            continue;
        }
        let values: HashSet<ValueKey> = f.values.iter()
            .map(|v| DaxValue::from_json_as(v, col_type).value_key()).collect();
        if values.is_empty() { continue; }
        let mut allowed = if f.operator.as_deref() == Some("notIn") {
            let mut domain: HashSet<ValueKey> = model.get_table(&f.table_id)
                .and_then(|t|t.get_col_idx(&f.column).map(|i|(t,i)))
                .map(|(t,i)|t.rows.iter().map(|r|r[i].value_key()).collect())
                .unwrap_or_default();
            if model.has_orphan_member(&f.table_id) { domain.insert(ValueKey::Blank); }
            domain.retain(|v|!values.contains(v));
            domain
        } else { values };
        // Input predicates intersect; CALCULATE replacement is unchanged.
        if let Some(previous)=ctx.filters.get(&f.table_id.to_lowercase()).and_then(|m|m.get(&f.column.to_lowercase())) {
            allowed.retain(|v|previous.contains(v));
        }
        ctx.set_column_filter(&f.table_id, &f.column, allowed);
    }
    // v0.12 Frente A2 (RLS): union (OR) every active role's `tablePermission`
    // predicate per table, evaluated once per row here (not removable by
    // ALL/REMOVEFILTERS/ALLSELECTED later — those only touch `ctx.filters`,
    // never `rls_row_masks` — mirroring how real RLS can't be bypassed by DAX).
    if !model.active_roles.is_empty() {
        ctx.rls_row_masks = build_effective_rls_masks(model);
    }
    // §2.3/§3: ALLSELECTED restores this query's starting ("visual") filter
    // state, not the model's unfiltered state (that's ALL/REMOVEFILTERS).
    // Captured once here, before any CALCULATE runs, and carried forward
    // unchanged through every nested CALCULATE/context transition.
    ctx.shadow = Some(Arc::new(ctx.clone()));
    ctx
}

/// Builds `FilterContext::rls_row_masks` from every active role's
/// `tablePermission` (union/OR per table), evaluating the boolean DAX
/// expression once per row (row context only, no outer filters — RLS
/// predicates are plain per-row expressions, not CALCULATE chains). A
/// predicate that fails to parse/evaluate fails CLOSED (the row is hidden,
/// never silently exposed) and is reported on stderr.
fn denied_model(model:&DaxModel)->HashMap<String,Arc<Vec<bool>>>{
    model.tables.iter().map(|(name,table)|(name.clone(),Arc::new(vec![false;table.rows.len()]))).collect()
}

/// Roles are additive, but relationship propagation belongs to each role
/// individually. OR-ing direct masks before propagation can change the
/// meaning of roles that constrain different tables.
fn build_effective_rls_masks(model:&DaxModel)->HashMap<String,Arc<Vec<bool>>>{
    if !model.security_policy_valid{return denied_model(model);}
    let mut union:Option<HashMap<String,Arc<Vec<bool>>>>=None;
    for name in &model.active_roles{
        let Some(role)=model.roles.iter().find(|r|r.name.eq_ignore_ascii_case(name)) else{return denied_model(model);};
        let next=if role.table_permissions.iter().any(|p|model.get_table(&p.table).is_none()){
            denied_model(model)
        }else{model.expand_security_masks(build_rls_row_masks(model,role))};
        if let Some(acc)=union.as_mut(){
            // Missing mask means this role grants every row in that table.
            acc.retain(|table,mask|{
                let Some(other)=next.get(table) else{return false;};
                if mask.len()!=other.len(){*mask=Arc::new(vec![false;mask.len()]);return true;}
                let joined=mask.iter().zip(other.iter()).map(|(a,b)|*a||*b).collect();
                *mask=Arc::new(joined);
                true
            });
        }else{union=Some(next);}
    }
    union.unwrap_or_else(||denied_model(model))
}

fn build_rls_row_masks(model: &DaxModel, role:&super::DaxRoleInput) -> HashMap<String, Arc<Vec<bool>>> {
    use crate::dax::evaluator::{evaluate_ast, RowContext};
    use crate::dax::parser::parse_dax;

    let mut by_table: HashMap<String, Vec<String>> = HashMap::new();
    for perm in &role.table_permissions {
        by_table.entry(perm.table.to_lowercase()).or_default().push(perm.filter_expression.clone());
    }

    let empty_ctx = FilterContext::default();
    let mut out = HashMap::new();
    for (tkey, exprs) in by_table {
        let Some(tbl) = model.tables.get(&tkey) else { continue };
        let mut mask = vec![true; tbl.rows.len()];
        for expr_src in &exprs {
            let parsed = match parse_dax(expr_src) {
                Ok(p) => p,
                Err(e) => {
                    eprintln!(
                        "aviso RLS: expressão de tablePermission inválida em '{}': {} ({})",
                        tkey, e, expr_src
                    );
                    mask.fill(false);
                    break;
                }
            };
            for (row_idx, visible_flag) in mask.iter_mut().enumerate().take(tbl.rows.len()) {
                if !*visible_flag {continue;}
                let row_stack = [RowContext { table: tbl, row_idx }];
                let visible = evaluate_ast(&parsed, model, &empty_ctx, &row_stack, &HashMap::new())
                    .map(|v| v.as_bool())
                    .unwrap_or(false);
                *visible_flag=visible;
            }
        }
        out.insert(tkey, Arc::new(mask));
    }
    out
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct NativeFilterInput {
    pub table_id: String,
    pub column: String,
    pub values: Vec<JsonValue>,
    /// v0.11 Frente H (item h): `"in"`/`None` = value-list membership (today's
    /// only behavior); `"between"` = an inclusive range over `values[0]`..`values[1]`
    /// (segmentador "Entre" and relative-date windows, which used to be
    /// flattened into a 2-value IN list in `VisualCard.tsx`, losing the
    /// operator — see `FilterContext::range_filters`).
    #[serde(default)]
    pub operator: Option<String>,
}

#[derive(Debug, Clone)]
pub struct RelOverride {
    pub from_table: String,
    pub from_column: String,
    pub to_table: String,
    pub to_column: String,
    pub activate: Option<bool>,
    pub direction: Option<String>,
}

/// §2.3: a filter over a *combination* of columns of one table (FILTER over
/// several columns, SUMMARIZE/VALUES used directly as a filter, multi-column
/// TREATAS). Unlike independent per-column filters — which AND each column's
/// allowed set separately and so let through combinations that were never
/// actually in the source table (e.g. (CategoriaA, SubB) when only
/// (CategoriaA, SubA) and (CategoriaB, SubB) exist) — a `TupleFilter` only
/// keeps rows whose exact tuple of values appears in `tuples`.
#[derive(Debug, Clone)]
pub struct TupleFilter {
    /// Lowercase table name.
    pub table: String,
    /// Lowercase column names, in a fixed order matching each tuple's order.
    pub columns: Vec<String>,
    pub tuples: HashSet<Vec<ValueKey>>,
}

#[derive(Debug, Clone, Default)]
pub struct FilterContext {
    /// table_lower -> col_lower -> allowed value keys
    pub filters: HashMap<String, HashMap<String, HashSet<ValueKey>>>,
    /// v0.11 Frente H (item h): table_lower -> col_lower -> inclusive [lo, hi]
    /// range (segmentador "Entre", relative-date windows). Kept separate from
    /// `filters` because a range can't be expressed as a finite allowed set.
    pub range_filters: HashMap<String, HashMap<String, (ValueKey, ValueKey)>>,
    /// Dynamic USERELATIONSHIP / CROSSFILTER overrides applied inside CALCULATE
    pub rel_overrides: Vec<RelOverride>,
    /// §2.3: multi-column tuple filters (see `TupleFilter`), on top of the
    /// per-column `filters` above.
    pub tuple_filters: Vec<TupleFilter>,
    /// §2.3/§3: the filter state this query started from (the visual's own
    /// filters/slicers, before any CALCULATE), for ALLSELECTED. `None` means
    /// "this context IS the shadow" (set once by `build_filter_context`);
    /// every CALCULATE clones the same `Arc` forward untouched.
    pub shadow: Option<Arc<FilterContext>>,
    /// v0.12 Frente A2 (RLS): table_lower -> row mask (true = visible),
    /// precomputed once in `build_filter_context` from the active roles'
    /// `tablePermission` DAX predicates (union/OR across roles for the same
    /// table). Consumed by `DaxModel::get_visible_row_indices` exactly like
    /// a permanent, non-removable column filter — it propagates through
    /// relationships the same way a slicer would. `Arc` keeps every
    /// `FilterContext::clone()` (CALCULATE, measure references...) cheap.
    pub rls_row_masks: HashMap<String, Arc<Vec<bool>>>,
}

impl FilterContext {
    pub fn set_column_filter(&mut self, table: &str, col: &str, allowed: HashSet<ValueKey>) {
        let t = table.to_lowercase();
        let c = col.to_lowercase();
        self.tuple_filters.retain(|tf| !(tf.table == t && tf.columns.contains(&c)));
        self.filters.entry(t).or_default().insert(c, allowed);
    }

    /// v0.11 Frente H (item h): inclusive range filter (`lo <= value <= hi`),
    /// for the segmentador "Entre" and relative-date windows.
    pub fn set_range_filter(&mut self, table: &str, col: &str, lo: ValueKey, hi: ValueKey) {
        let t = table.to_lowercase();
        let c = col.to_lowercase();
        self.tuple_filters.retain(|tf| !(tf.table == t && tf.columns.contains(&c)));
        self.range_filters.entry(t).or_default().insert(c, (lo, hi));
    }

    /// Replaces (or adds) the tuple filter with this exact `(table, columns)`
    /// signature; any single-column filter already on one of those columns
    /// stays (a tuple filter narrows further, it doesn't replace column filters
    /// on *other* columns).
    pub fn set_tuple_filter(&mut self, table: &str, columns: &[String], tuples: HashSet<Vec<ValueKey>>) {
        let t = table.to_lowercase();
        let cols: Vec<String> = columns.iter().map(|c| c.to_lowercase()).collect();
        self.tuple_filters.retain(|tf| !(tf.table == t && tf.columns == cols));
        self.tuple_filters.push(TupleFilter { table: t, columns: cols, tuples });
    }

    pub fn clear_table(&mut self, table: &str) {
        let t = table.to_lowercase();
        self.filters.remove(&t);
        self.tuple_filters.retain(|tf| tf.table != t);
    }

    pub fn clear_column(&mut self, table: &str, col: &str) {
        let t = table.to_lowercase();
        let c = col.to_lowercase();
        if let Some(cols) = self.filters.get_mut(&t) {
            cols.remove(&c);
        }
        // ALL(col) on a column that participates in a tuple filter drops the
        // whole tuple constraint (losing the other columns' restriction too):
        // a simplification of the DAX marginalization rule, documented in
        // docs/RUST_ENGINE_2.md §2.3.
        self.tuple_filters.retain(|tf| !(tf.table == t && tf.columns.contains(&c)));
    }

    pub fn clear_except(&mut self, table: &str, keep_cols: &[String]) {
        let t = table.to_lowercase();
        let keep: HashSet<String> = keep_cols.iter().map(|s| s.to_lowercase()).collect();
        if let Some(cols) = self.filters.get_mut(&t) {
            cols.retain(|k, _| keep.contains(k));
        }
        self.tuple_filters
            .retain(|tf| tf.table != t || tf.columns.iter().all(|c| keep.contains(c)));
    }

    /// Context ALLSELECTED should restore: this query's starting filter
    /// state (shadow), or `self` when `self` already IS the shadow (no
    /// CALCULATE has run yet since `build_filter_context`).
    pub fn shadow_ctx(&self) -> &FilterContext {
        self.shadow.as_deref().unwrap_or(self)
    }
}

#[cfg(test)]
mod imported_filter_tests {
    use super::*;
    use crate::dax::{DaxTableInput,DaxModelSyncPayload};
    #[test]
    fn not_in_intersects_with_in_without_flipping_exclusion() {
        let mut model=DaxModel::new();
        model.sync_from_payload(DaxModelSyncPayload{tables:vec![DaxTableInput{name:"Orders".into(),columns:vec!["Status".into()],rows:["Completed","Pending","Cancelled"].iter().map(|s|serde_json::json!({"Status":s}).as_object().unwrap().clone()).collect(),..Default::default()}],relationships:vec![],measures:vec![],functions:vec![]});
        let f=|op:&str,values:Vec<JsonValue>|NativeFilterInput{table_id:"Orders".into(),column:"Status".into(),operator:Some(op.into()),values};
        let excluded=f("notIn",vec![serde_json::json!("Cancelled")]);
        let included=f("in",vec![serde_json::json!("Pending"),serde_json::json!("Cancelled")]);
        for filters in [vec![excluded.clone(),included.clone()],vec![included,excluded]] {
            let ctx=build_filter_context(&filters,&model);
            assert_eq!(model.get_visible_row_indices("Orders",&ctx),vec![1]);
        }
        let ctx=build_filter_context(&[f("notIn",vec![serde_json::json!("Completed"),serde_json::json!("Pending"),serde_json::json!("Cancelled")])],&model);
        assert!(model.get_visible_row_indices("Orders",&ctx).is_empty());
    }
}
