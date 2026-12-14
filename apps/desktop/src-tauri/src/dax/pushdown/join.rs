//! Join planning: builds the two-table `FROM` (base + at most one more,
//! "extra") round 1 supports. The fact table is always `b0` (the driving
//! side) and any reached table — dimension for the category/filters, or a
//! table referenced by a `CALCULATE` filter — joins in as `b1` via a `LEFT
//! JOIN`.
//!
//! v0.12 Frente B (paridade de agrupamento): earlier rounds re-based `b0`
//! onto the category's own table when grouping by a dimension column, so
//! every dimension row (even one with no matching fact row) was a
//! candidate group. That deliberately matched the DAX engine's OLD
//! behavior, which dropped a fact row whose FK had no matching dimension
//! row ("orphan") instead of summing it into the dimension's blank member
//! — see the removed `set_base_table`'s old doc comment in git history and
//! `query_planner::try_vectorized_star_group_agg`'s doc comment for the
//! correction and its SQLBI/dax.guide citations. Once the DAX engine
//! started attributing orphans to the blank member ("Sem dados"), staying
//! fact-driven here does the same thing for free: `LEFT JOIN dim AS b1 ON
//! fact.fk = dim.key` naturally produces a `NULL`-keyed group for orphan
//! fact rows (`NULLIF`-folded into the same bucket literal blank dimension
//! values use, in `pushdown::execute_grouped`) — no extra SQL needed. A
//! dimension row with NO matching fact row at all simply never appears as
//! a group, same outcome as before (`execute_grouped` already drops any
//! category whose every y-value is NULL).
//!
//! Only one `b1` table total is allowed (round 1: one dimension axis per
//! visual, see `dax::pushdown` module doc); a second distinct table rejects.

use super::super::duckdb_load::quote_ident;
use super::super::{ColumnType, DaxModel, DaxRelationshipInput, DaxValue};
use std::collections::HashSet;

pub(super) struct Joiner<'m> {
    model: &'m DaxModel,
    fact_key: String,
    base_key: String,
    pub(super) base_duckdb: String,
    extra: Option<(String, String)>,
    join_sql: Option<String>,
}

impl<'m> Joiner<'m> {
    pub(super) fn new(model: &'m DaxModel, fact_key: String, fact_duckdb: String) -> Self {
        Joiner {
            model,
            base_key: fact_key.clone(),
            base_duckdb: fact_duckdb,
            fact_key,
            extra: None,
            join_sql: None,
        }
    }

    pub(super) fn fact_key_for_measures(&self) -> String {
        self.fact_key.clone()
    }

    /// v0.12 Frente B: the fact table is always `b0` now (see module doc),
    /// so there's never a `LEFT JOIN` phantom row ambiguity on the driving
    /// side — every row of `b0` is a real fact row. Kept as a function
    /// (rather than inlining `"1"` at each call site) so `translate.rs`'s
    /// COUNT-family wrapping reads the same either way.
    pub(super) fn row_presence_sql(&self) -> String {
        "1".to_string()
    }

    pub(super) fn join_sql(&self) -> String {
        self.join_sql.as_ref().map(|j| format!(" {}", j)).unwrap_or_default()
    }

    fn col_type(&self, table_key: &str, column: &str) -> Option<ColumnType> {
        let tbl = self.model.get_table(table_key)?;
        let cidx = tbl.get_col_idx(column)?;
        tbl.col_types.get(cidx).copied()
    }

    /// v0.12 Frente B (item 2 — agrupamento de texto sem diferenciar
    /// maiúsculas): true when `table_key.column` has two rows whose text
    /// differs only by case (e.g. "ABC"/"abc") — i.e. SQL's case-SENSITIVE
    /// `=`/`GROUP BY` would treat them as distinct members, disagreeing
    /// with the DAX engine's `ValueKey::Text` fold (`trim().to_lowercase()`
    /// — see `dax::mod.rs`). Checked against the model's own already
    /// in-memory row data (dimension tables are small; this never touches
    /// the potentially huge fact table pushdown exists to avoid
    /// materializing).
    pub(super) fn text_case_collision(&self, table_key: &str, column: &str) -> bool {
        let Some(tbl) = self.model.get_table(table_key) else {
            return false;
        };
        let Some(cidx) = tbl.get_col_idx(column) else {
            return false;
        };
        let mut exact: HashSet<String> = HashSet::new();
        let mut folded: HashSet<String> = HashSet::new();
        for row in &tbl.rows {
            if let DaxValue::Text(s) = &row[cidx] {
                let t = s.trim();
                if t.is_empty() {
                    continue;
                }
                exact.insert(t.to_string());
                folded.insert(t.to_lowercase());
            }
        }
        exact.len() != folded.len()
    }

    /// SQL for `table_key.column`, resolving which alias (`b0`/`b1`) hosts
    /// it, joining the second table in on first use (always `fact -> dim`
    /// direction now — see module doc).
    pub(super) fn col_ref(&mut self, table_key: &str, column: &str) -> Result<String, String> {
        if table_key == self.base_key {
            return Ok(format!("b0.{}", quote_ident(column)));
        }
        if let Some((ek, ea)) = self.extra.clone() {
            if table_key == ek {
                return Ok(format!("{}.{}", ea, quote_ident(column)));
            }
            return Err(format!(
                "tabela '{}' não suportada no pushdown junto de '{}'/'{}' (round 1 só junta 2 tabelas)",
                table_key, self.base_key, ek
            ));
        }
        let rel = self.find_rel(&self.fact_key, table_key).ok_or_else(|| {
            format!("sem relacionamento ativo e unidirecional de '{}' para '{}'", self.fact_key, table_key)
        })?;
        let dim_duckdb = self
            .model
            .duckdb_table_name(table_key)
            .ok_or_else(|| format!("tabela '{}' sem tabela DuckDB", table_key))?
            .to_string();
        // v0.12 Frente B: a Text relationship key compared case-sensitively
        // (`IS NOT DISTINCT FROM`) would disagree with the DAX engine's
        // case-insensitive `value_key()` match (e.g. FK "ABC" must match a
        // dimension key "abc") the moment the key column actually holds
        // case variants. Detecting and folding that case in SQL can't also
        // guarantee the group label a collision would need (which exact
        // casing "wins"), so this rejects outright instead of guessing —
        // falls back to the always-correct DAX engine, per this module's
        // "nunca aproxima" rule.
        if self.col_type(&self.fact_key, &rel.from_column) == Some(ColumnType::Text)
            && (self.text_case_collision(&self.fact_key, &rel.from_column) || self.text_case_collision(table_key, &rel.to_column))
        {
            return Err(format!(
                "relacionamento '{}[{}]' -> '{}[{}]': chave de texto tem valores que diferem só em \
                 maiúsculas/minúsculas (ex.: 'ABC'/'abc') — pushdown não garante paridade de rótulo/contagem, \
                 cai para o motor DAX",
                self.fact_key, rel.from_column, table_key, rel.to_column
            ));
        }
        self.join_sql = Some(format!(
            "LEFT JOIN {} AS b1 ON b0.{} IS NOT DISTINCT FROM b1.{}",
            quote_ident(&dim_duckdb),
            quote_ident(&rel.from_column),
            quote_ident(&rel.to_column),
        ));
        self.extra = Some((table_key.to_string(), "b1".to_string()));
        Ok(format!("b1.{}", quote_ident(column)))
    }

    /// The single active, non-bidirectional relationship from `from_key` to
    /// `to_key`. Inactive (`is_active == false`) and bidirectional
    /// (`cross_filter_direction == "both"`) relationships are deliberately
    /// excluded, not just skipped: the Frente A differential test requires
    /// both to fall back to the DAX engine rather than being approximated
    /// as a plain one-way join.
    fn find_rel(&self, from_key: &str, to_key: &str) -> Option<&'m DaxRelationshipInput> {
        self.model.relationships.iter().find(|r| {
            r.is_active
                && !r.cross_filter_direction.eq_ignore_ascii_case("both")
                && r.from_table.to_lowercase() == from_key
                && r.to_table.to_lowercase() == to_key
        })
    }
}
