pub mod ast;
pub mod calculated;
pub mod duckdb_load;
pub mod evaluator;
pub mod functions;
pub mod lexer;
pub mod parser;
pub mod pushdown;
pub mod query_planner;
/// v0.11 Frente I: N níveis nas COLUNAS da matriz (gancho mínimo em
/// `query_planner.rs`; toda a lógica — árvore, subtotal por nível e a
/// interseção linha×coluna — mora aqui).
pub mod matrix_columns;
pub mod query_view;
pub mod uniqueness;
pub mod udf;
pub mod visual_calcs;
#[cfg(test)]
mod tests_duckdb_sync;

use std::collections::{HashMap, HashSet, VecDeque};


// v0.13 Rodada 2 (Frente F): dividido em submódulos (só MOVE, com
// `pub use` para manter todo call site existente funcionando sem
// mudança de caminho/comportamento) — `dax/mod.rs` tinha ~2.300 linhas.
mod filter_context;
mod value;
mod table_data;
mod model_inputs;
pub use filter_context::{build_filter_context, ColumnType, FilterContext, NativeFilterInput, RelOverride, TupleFilter, ValueKey};
pub use value::DaxValue;
pub use table_data::DaxTableData;
pub use model_inputs::{
    CalcGroupRuntime, DaxCalcGroupInput, DaxCalcItemInput, DaxMeasureInput, DaxModelSyncPayload, DaxRelationshipInput,
    DaxRoleInput, DaxRoleTablePermission, DaxTableInput, DaxUdfInput,
};

#[derive(Debug, Clone)]
pub struct DaxModel {
    pub tables: HashMap<String, DaxTableData>,
    pub relationships: Vec<DaxRelationshipInput>,
    pub measures: HashMap<String, DaxMeasureInput>,
    /// Chaves de filtro pré-calculadas no sync: tabela -> coluna -> linha.
    /// A propagação de filtros compara milhões de células por consulta; sem
    /// isso cada comparação de texto alocava um `to_lowercase()`.
    key_cache: HashMap<String, Vec<Vec<ValueKey>>>,
    /// DuckDB version each DAX table key was last loaded at (só para
    /// `duckdb_table`-backed tables), so a repeated sync with the same
    /// version can reuse `tables`/`key_cache` instead of reloading.
    duckdb_table_versions: HashMap<String, u64>,
    /// table_key (lowercase) -> set of calculated column names (lowercase)
    /// on that table. CALENDARAUTO (and anything else honoring
    /// "ignores calculated tables and calculated columns") must skip these.
    pub calculated_columns: HashMap<String, HashSet<String>>,
    /// Errors from materializing calculated tables/columns during the last
    /// sync, keyed by `"table"` (table-level, e.g. a dependency cycle) or
    /// `"table.column"` (a calculated column's DAX failed to evaluate).
    /// Surfaced inline by the UI's formula editor (see `src/dax/calculated`).
    pub calculated_errors: HashMap<String, String>,
    /// v0.11 Frente A (pushdown): DAX table key (lowercase) -> the DuckDB
    /// table name that physically backs it (`DaxTableInput::duckdb_table`).
    /// Tables without a DuckDB source (sample data, manual entry...) have no
    /// entry here, which is exactly the signal `pushdown` needs to bail out
    /// to the DAX engine (no physical table to push SQL down to).
    duckdb_table_names: HashMap<String, String>,
    /// v0.11 Rodada 2 Frente F: table_key (lowercase) -> col_key (lowercase)
    /// -> TMDL `formatString`, carried over from `DaxTableInput::column_format_strings`.
    column_format_strings: HashMap<String, HashMap<String, String>>,
    /// v0.12 Frente A2: calculation groups found on `DaxTableInput::calculation_group`
    /// during the last sync (one entry per calc-group table).
    pub calc_groups: Vec<CalcGroupRuntime>,
    /// v0.12 Frente A2: RLS role definitions. Not part of the model sync
    /// payload — loaded by the `set_rls_roles` Tauri command (TMDL
    /// `definition/roles/*.tmdl`, or the UI's own role editor), independent
    /// from table/measure sync so switching roles never requires resyncing
    /// the whole model.
    pub roles: Vec<DaxRoleInput>,
    /// v0.12 Frente A2: names (case-insensitive) of the roles currently
    /// "viewed as" (`set_active_roles` Tauri command). Empty = unrestricted
    /// (admin). Several active roles union (OR) their visible rows per table.
    pub active_roles: Vec<String>,
    /// v0.12 Frente A2: simulated user returned by `USERPRINCIPALNAME()`/
    /// `USERNAME()` (`set_simulated_user` Tauri command). Empty by default.
    pub simulated_user: String,
    /// Bug #3c (v0.12-D): qual lado é o "1" (dimensão) de cada relacionamento
    /// em `relationships`, descoberto pelos DADOS (unicidade real da coluna),
    /// não pela posição `from`/`to` nem por um campo de cardinalidade digitado
    /// pelo usuário — exatamente como o Power BI decide ao criar o
    /// relacionamento. `true` = `from_table` é o lado 1 (precisa inverter a
    /// propagação de filtro, que por padrão assume `to`=1/`from`=N).
    /// Calculado uma vez em `sync_from_payload` (não a cada avaliação — uma
    /// contagem de distintos custa caro em tabelas grandes).
    relationship_from_is_one: Vec<bool>,
    /// v0.13 Frente B: UDF library, parsed from the sync payload's
    /// `functions` field (or from TMDL `functions.tmdl` on project open).
    /// Keyed by uppercase name for case-insensitive lookup, matching every
    /// other DAX identifier resolution in this engine.
    pub udfs: HashMap<String, udf::UdfDef>,
    /// Parse errors from the last sync, keyed by UDF name (not uppercased,
    /// as typed): a UDF whose signature/body failed to parse is dropped
    /// from `udfs` (never callable) but its error is kept here so
    /// diagnostics (and tests) can inspect *why*, without needing a second
    /// Tauri round-trip. The UI's own save-time check goes through the
    /// dedicated `validate_udf_definition` command instead.
    pub udf_errors: HashMap<String, String>,
}

impl Default for DaxModel {
    fn default() -> Self {
        Self::new()
    }
}

impl DaxModel {
    pub fn new() -> Self {
        Self {
            tables: HashMap::new(),
            relationships: Vec::new(),
            measures: HashMap::new(),
            key_cache: HashMap::new(),
            duckdb_table_versions: HashMap::new(),
            calculated_columns: HashMap::new(),
            calculated_errors: HashMap::new(),
            duckdb_table_names: HashMap::new(),
            column_format_strings: HashMap::new(),
            calc_groups: Vec::new(),
            roles: Vec::new(),
            active_roles: Vec::new(),
            simulated_user: String::new(),
            relationship_from_is_one: Vec::new(),
            udfs: HashMap::new(),
            udf_errors: HashMap::new(),
        }
    }

    fn build_key_cache(tbl: &DaxTableData) -> Vec<Vec<ValueKey>> {
        (0..tbl.columns.len())
            .map(|c| tbl.rows.iter().map(|r| r.get(c).map(DaxValue::value_key).unwrap_or(ValueKey::Blank)).collect())
            .collect()
    }

    /// Chaves da coluna `col` da tabela `tkey` (minúscula), do cache quando
    /// ele está consistente com a tabela, senão calculadas na hora.
    fn column_keys<'a>(&'a self, tkey: &str, tbl: &DaxTableData, col: usize) -> std::borrow::Cow<'a, [ValueKey]> {
        match self.key_cache.get(tkey).and_then(|cols| cols.get(col)) {
            Some(keys) if keys.len() == tbl.rows.len() => std::borrow::Cow::Borrowed(keys.as_slice()),
            _ => std::borrow::Cow::Owned(tbl.rows.iter().map(|r| r[col].value_key()).collect()),
        }
    }

    pub fn sync_from_payload(&mut self, payload: DaxModelSyncPayload) {
        self.sync_from_payload_with_duckdb(payload, HashMap::new());
    }

    /// Like `sync_from_payload`, but tables whose `duckdb_table` was
    /// (re)loaded by the caller are passed in `freshly_loaded`
    /// (duckdb-table-name.lowercase() -> (version, data)). Tables with a
    /// `duckdb_table` NOT present in `freshly_loaded` are assumed unchanged
    /// since the last sync and reuse the previously cached `DaxTableData`
    /// when one exists; if none exists yet (first sync, or the DuckDB table
    /// was missing), they fall back to the JSON `rows` sent in the payload,
    /// with a warning on stderr — this is the project-reopen path, since
    /// DuckDB is in-memory and does not yet have the table right after a
    /// project loads (see `open_pbip_project`/`sync_model_to_rust` callers).
    pub fn sync_from_payload_with_duckdb(
        &mut self,
        payload: DaxModelSyncPayload,
        mut freshly_loaded: HashMap<String, (u64, DaxTableData)>,
    ) {
        let mut new_tables = HashMap::new();
        let mut new_key_cache = HashMap::new();
        let mut new_versions = HashMap::new();
        // Calculated tables (TMDL `calculated` partition / "Nova tabela")
        // aren't built from `rows`; they're materialized below, in
        // dependency order, once every non-calculated table is in place.
        let mut calc_table_inputs: Vec<crate::dax::calculated::CalcTableInput> = Vec::new();
        // table_key -> (col_key -> expression), for every table (base or
        // calculated) that has calculated columns.
        let mut calc_column_inputs: HashMap<String, HashMap<String, String>> = HashMap::new();
        let mut new_duckdb_names = HashMap::new();
        let mut new_format_strings: HashMap<String, HashMap<String, String>> = HashMap::new();
        let mut new_calc_groups: Vec<CalcGroupRuntime> = Vec::new();
        for t in payload.tables {
            let key = t.name.to_lowercase();
            if let Some(cg) = &t.calculation_group {
                let group_column = t.columns.first().cloned().unwrap_or_else(|| "Name".to_string());
                new_calc_groups.push(CalcGroupRuntime {
                    table: key.clone(),
                    column: group_column.to_lowercase(),
                    precedence: cg.precedence,
                    items: cg.items.clone(),
                });
            }
            if let Some(duckdb_name) = &t.duckdb_table {
                new_duckdb_names.insert(key.clone(), duckdb_name.clone());
            }
            if !t.column_format_strings.is_empty() {
                new_format_strings.insert(
                    key.clone(),
                    t.column_format_strings.iter().map(|(c, f)| (c.to_lowercase(), f.clone())).collect(),
                );
            }
            if !t.calculated_columns.is_empty() {
                calc_column_inputs.insert(
                    key.clone(),
                    t.calculated_columns.iter().map(|(c, e)| (c.to_lowercase(), e.clone())).collect(),
                );
            }
            if t.is_calculated {
                calc_table_inputs.push(crate::dax::calculated::CalcTableInput {
                    name: t.name.clone(),
                    expression: t.expression.clone().unwrap_or_default(),
                });
                continue;
            }
            let sort_by: HashMap<String, String> = t
                .sort_by_columns
                .iter()
                .map(|(c, sb)| (c.to_lowercase(), sb.clone()))
                .collect();
            if let Some(duckdb_name) = &t.duckdb_table {
                let dkey = duckdb_name.to_lowercase();
                if let Some((version, mut data)) = freshly_loaded.remove(&dkey) {
                    // Row context, lineage and RELATED resolve semantic names.
                    // Keep the physical DuckDB identifier in duckdb_table_names.
                    data.name = t.name.clone();
                    data.sort_by_columns = sort_by;
                    new_key_cache.insert(key.clone(), Self::build_key_cache(&data));
                    new_versions.insert(key.clone(), version);
                    new_tables.insert(key, data);
                    continue;
                }
                if let (Some(mut old_data), Some(&old_version)) =
                    (self.tables.remove(&key), self.duckdb_table_versions.get(&key))
                {
                    old_data.name = t.name.clone();
                    old_data.sort_by_columns = sort_by;
                    // old_data is byte-for-byte the same as last sync (version
                    // unchanged), so its previously computed key cache is
                    // still valid; only rebuild if it somehow wasn't cached.
                    let cache = self
                        .key_cache
                        .remove(&key)
                        .unwrap_or_else(|| Self::build_key_cache(&old_data));
                    new_key_cache.insert(key.clone(), cache);
                    new_versions.insert(key.clone(), old_version);
                    new_tables.insert(key, old_data);
                    continue;
                }
                eprintln!(
                    "aviso: tabela DuckDB '{}' (para a tabela do modelo '{}') não pôde ser carregada; \
                     usando as linhas de amostra enviadas pelo frontend como fallback temporário",
                    duckdb_name, t.name
                );
            }
            let mut data = DaxTableData::from_json_rows_typed(&t.name, t.columns.clone(), &t.rows, &t.column_types);
            data.sort_by_columns = sort_by;
            new_key_cache.insert(key.clone(), Self::build_key_cache(&data));
            new_tables.insert(key, data);
        }
        self.tables = new_tables;
        self.key_cache = new_key_cache;
        self.duckdb_table_versions = new_versions;
        self.duckdb_table_names = new_duckdb_names;
        self.column_format_strings = new_format_strings;
        self.calc_groups = new_calc_groups;
        self.relationships = payload.relationships;
        self.measures.clear();
        for m in payload.measures {
            self.measures.insert(m.name.to_lowercase(), m);
        }
        self.calculated_columns = calc_column_inputs
            .iter()
            .map(|(t, cols)| (t.clone(), cols.keys().cloned().collect()))
            .collect();
        self.calculated_errors.clear();
        let table_errors = crate::dax::calculated::materialize_calculated_tables(self, calc_table_inputs);
        self.calculated_errors.extend(table_errors);
        let column_errors = crate::dax::calculated::materialize_calculated_columns(self, &calc_column_inputs);
        self.calculated_errors.extend(column_errors);
        // Existing columns can be overwritten by calculated-column sync;
        // invalidate their cached filter/relationship keys.
        for key in calc_column_inputs.keys() {
            if let Some(table) = self.tables.get(key) {
                self.key_cache.insert(key.clone(), Self::build_key_cache(table));
            }
        }
        self.relationship_from_is_one = self.compute_relationship_cardinality_sides();
        self.sync_udfs(payload.functions);
    }

    /// v0.13 Frente B: parses each UDF library entry independently (one
    /// bad definition never blocks the others, same philosophy as
    /// `calculated_errors` for calculated tables/columns). Accepted
    /// definitions replace `self.udfs` wholesale; rejected ones are
    /// recorded in `self.udf_errors` instead of being left stale from a
    /// previous sync.
    fn sync_udfs(&mut self, functions: Vec<DaxUdfInput>) {
        let mut new_udfs = HashMap::new();
        let mut new_errors = HashMap::new();
        for f in functions {
            match udf::parse_udf_definition(&f.name, &f.params, &f.body) {
                Ok(def) => {
                    new_udfs.insert(def.name.to_uppercase(), def);
                }
                Err(e) => {
                    new_errors.insert(f.name.clone(), e);
                }
            }
        }
        self.udfs = new_udfs;
        self.udf_errors = new_errors;
    }

    /// Bug #3c (v0.12-D) / v0.12.1 (fix): para cada relacionamento, decide
    /// qual lado é o "1" (dimensão) honrando SEMPRE a cardinalidade
    /// DECLARADA (`DaxRelationshipInput::cardinality`, vinda da UI/TMDL) —
    /// nunca a unicidade real dos dados:
    /// - "1:N": `from_table` é o lado 1.
    /// - "N:1" (default, inclusive payloads antigos sem o campo), "1:1" e
    ///   "N:N": `to_table` é o lado 1 (ou, no caso de "1:1", os dois —
    ///   ver o uso de `cardinality == "1:1"` em `evaluate_filtered_rows`
    ///   para a propagação nos dois sentidos).
    ///
    /// v0.12.0 tinha aqui uma heurística que, para "N:1", invertia o lado
    /// silenciosamente quando `to_table` não tinha valores únicos mas
    /// `from_table` tinha — pensada para projetos salvos antes deste campo
    /// existir. Na prática ela inverteu relacionamentos que o usuário
    /// declarou explicitamente (ex.: `fAberturas[Mês/Ano] -> N:1 ->
    /// dCalendario[Mês/Ano]`, com `dCalendario` repetido): o filtro parava
    /// de propagar no sentido que o usuário esperava, sem nenhum aviso.
    /// Como o Power BI faz: a cardinalidade escolhida manda, ponto — se os
    /// dados contradizem o lado "1" declarado, isso é um relacionamento
    /// INVÁLIDO que a UI deve recusar/avisar (ver `relationshipRules.ts`
    /// `checkRelationshipCardinality`), nunca algo que o motor corrija
    /// trocando o sentido do filtro por baixo dos panos. Calculado uma vez
    /// por sync, nunca por avaliação.
    fn compute_relationship_cardinality_sides(&self) -> Vec<bool> {
        self.relationships
            .iter()
            .map(|rel| rel.cardinality.eq_ignore_ascii_case("1:N"))
            .collect()
    }

    pub fn get_table(&self, name: &str) -> Option<&DaxTableData> {
        self.tables.get(&name.trim().to_lowercase())
    }

    /// Inserts a freshly materialized calculated table (`dax::calculated`)
    /// into the model, rebuilding its filter-key cache so later evaluations
    /// (including dependent calculated tables/columns) see it immediately.
    pub fn insert_calculated_table(&mut self, key: &str, data: DaxTableData) {
        let cache = Self::build_key_cache(&data);
        self.key_cache.insert(key.to_string(), cache);
        self.tables.insert(key.to_string(), data);
    }

    pub fn get_measure(&self, name: &str) -> Option<&DaxMeasureInput> {
        self.measures.get(&name.trim().to_lowercase())
    }

    /// v0.11 Rodada 2 Frente F (bugfix): the model's (TMDL or
    /// frontend-derived) `formatString` for measure `name`, if any reached
    /// Rust. Used by the DAX Query View to give a `DEFINE MEASURE` that
    /// wraps a single real measure (e.g. `[Teste] = [Faturamento] * 2`) that
    /// measure's own format (see `query_view::qexec::infer_measure_format`).
    pub fn measure_format_string(&self, name: &str) -> Option<&str> {
        self.get_measure(name).and_then(|m| m.format_string.as_deref())
    }

    /// v0.11 Frente A (pushdown): the DuckDB table name backing `dax_table`
    /// (by its DAX model name, any case), if any. `None` means this table
    /// has no physical DuckDB table (sample/manual data) and pushdown must
    /// fall back to the DAX engine.
    pub fn duckdb_table_name(&self, dax_table: &str) -> Option<&str> {
        self.duckdb_table_names
            .get(&dax_table.trim().to_lowercase())
            .map(String::as_str)
    }

    /// v0.11 Rodada 2 Frente F: the model's TMDL `formatString` for
    /// `table[column]`, if the importer captured one. `None` means "no
    /// explicit format" (caller falls back to the column's `ColumnType`
    /// default), not "format with an empty string".
    pub fn column_format_string(&self, table: &str, column: &str) -> Option<&str> {
        self.column_format_strings
            .get(&table.trim().to_lowercase())?
            .get(&column.trim().to_lowercase())
            .map(String::as_str)
    }

    /// §3 item 3 / blank member: true when some active many-to-one relationship
    /// into `dim_table` has fact rows whose (non-blank) FK value doesn't match
    /// any row of the dimension's key column — i.e. VertiPaq would add a blank
    /// row to `dim_table`. VALUES()/ADDCOLUMNS over it must surface that blank
    /// member; ALL/DISTINCT and the physical table itself never do.
    pub fn has_orphan_member(&self, dim_table: &str) -> bool {
        self.relationships.iter().any(|rel| {
            rel.is_active
                && !rel.cardinality.eq_ignore_ascii_case("N:N")
                && rel.to_table.eq_ignore_ascii_case(dim_table)
                && (|| -> Option<bool> {
                    let dim = self.get_table(dim_table)?;
                    let dim_cidx = dim.get_col_idx(&rel.to_column)?;
                    let fact = self.get_table(&rel.from_table)?;
                    let fact_cidx = fact.get_col_idx(&rel.from_column)?;
                    let dim_keys: HashSet<ValueKey> =
                        dim.rows.iter().map(|r| r[dim_cidx].value_key()).collect();
                    Some(fact.rows.iter().any(|r| {
                        let k = r[fact_cidx].value_key();
                        !matches!(k, ValueKey::Blank) && !dim_keys.contains(&k)
                    }))
                })()
                .unwrap_or(false)
        })
    }

    /// v0.12 Frente B: true when nothing in `ctx` currently active on
    /// `table_key` (direct column filters, ranges, tuple filters) would
    /// exclude a hypothetical, all-columns-BLANK row of that table — i.e.
    /// the VertiPaq "membro em branco" is still part of the table's
    /// visible set. A range or tuple filter always excludes it (a range
    /// never admits BLANK — see the comment on `range_filters` below in
    /// this same function; a tuple filter requires an exact observed
    /// combination, which the virtual row never had). A direct column
    /// filter excludes it only if that column's allowed set doesn't
    /// contain `ValueKey::Blank` (e.g. a slicer selecting specific named
    /// values, with "(Em branco)" unchecked).
    fn blank_member_visible(&self, table_key: &str, ctx: &FilterContext) -> bool {
        if ctx.range_filters.get(table_key).is_some_and(|m| !m.is_empty()) {
            return false;
        }
        if ctx.tuple_filters.iter().any(|tf| tf.table == table_key) {
            return false;
        }
        if ctx.rls_row_masks.contains_key(table_key) {
            return false;
        }
        if let Some(cols) = ctx.filters.get(table_key) {
            if cols.values().any(|allowed| !allowed.contains(&ValueKey::Blank)) {
                return false;
            }
        }
        true
    }

    /// Computes visible row indices for `target_table` under `ctx` by propagating active relationships.
    pub fn get_visible_row_indices(&self, target_table: &str, ctx: &FilterContext) -> Vec<usize> {
        let Some(tbl) = self.get_table(target_table) else {
            return Vec::new();
        };
        if ctx.filters.is_empty() && ctx.tuple_filters.is_empty() && ctx.range_filters.is_empty() && ctx.rls_row_masks.is_empty() {
            return (0..tbl.rows.len()).collect();
        }

        let masks=self.compute_visibility_masks(ctx);
        masks.get(&target_table.trim().to_lowercase()).into_iter()
            .flat_map(|mask|mask.iter().enumerate())
            .filter_map(|(i,&visible)|visible.then_some(i)).collect()
    }

    /// Freeze security restrictions using the base relationship graph, before
    /// any visual filters or DAX relationship overrides can take effect.
    /// Keep direct masks even when all rows pass, for virtual blank semantics.
    pub(crate) fn expand_security_masks(&self, direct:HashMap<String,std::sync::Arc<Vec<bool>>>) -> HashMap<String,std::sync::Arc<Vec<bool>>> {
        if direct.is_empty(){return direct;}
        let security=FilterContext{rls_row_masks:direct.clone(),..Default::default()};
        let mut result=direct;
        for (table,mask) in self.compute_visibility_masks(&security) {
            if result.contains_key(&table)||mask.iter().any(|visible|!*visible){
                result.insert(table,std::sync::Arc::new(mask));
            }
        }
        result
    }

    fn compute_visibility_masks(&self,ctx:&FilterContext)->HashMap<String,Vec<bool>>{
        // Start with direct column filters on every table
        let mut table_masks: HashMap<String, Vec<bool>> = HashMap::new();
        for (tkey, tdata) in &self.tables {
            let mut mask = vec![true; tdata.rows.len()];
            // v0.12 Frente A2 (RLS): a permanent per-row restriction, applied
            // before any other filter — never removable by ALL/REMOVEFILTERS.
            if let Some(rls_mask) = ctx.rls_row_masks.get(tkey) {
                for (r_idx, visible) in rls_mask.iter().enumerate() {
                    if r_idx < mask.len() && !visible {
                        mask[r_idx] = false;
                    }
                }
            }
            if let Some(col_filters) = ctx.filters.get(tkey) {
                for (ckey, allowed) in col_filters {
                    if let Some(cidx) = tdata.get_col_idx(ckey) {
                        let keys = self.column_keys(tkey, tdata, cidx);
                        for (r_idx, k) in keys.iter().enumerate() {
                            if mask[r_idx] && !allowed.contains(k) {
                                mask[r_idx] = false;
                            }
                        }
                    }
                }
            }
            // v0.11 Frente H (item h): inclusive range ("Entre"/relative-date).
            // A BLANK value never satisfies a range (same as DAX: BLANK is
            // excluded from `x >= lo && x <= hi` unless lo/hi themselves
            // coerce it in, which we don't special-case here).
            if let Some(col_ranges) = ctx.range_filters.get(tkey) {
                for (ckey, (lo, hi)) in col_ranges {
                    if let Some(cidx) = tdata.get_col_idx(ckey) {
                        let keys = self.column_keys(tkey, tdata, cidx);
                        for (r_idx, k) in keys.iter().enumerate() {
                            if mask[r_idx] && (matches!(k, ValueKey::Blank) || k < lo || k > hi) {
                                mask[r_idx] = false;
                            }
                        }
                    }
                }
            }
            table_masks.insert(tkey.clone(), mask);
        }

        // §2.3: tuple filters (FILTER over several columns, SUMMARIZE/VALUES used
        // directly as a filter, multi-column TREATAS) keep only rows whose exact
        // tuple of values was in the source table — a per-column AND would let
        // through combinations that never actually occurred together.
        for tf in &ctx.tuple_filters {
            let Some(tdata) = self.tables.get(&tf.table) else { continue };
            let cidxs: Vec<usize> = tf.columns.iter().filter_map(|c| tdata.get_col_idx(c)).collect();
            if cidxs.len() != tf.columns.len() {
                continue;
            }
            if let Some(mask) = table_masks.get_mut(&tf.table) {
                for (r_idx, row) in tdata.rows.iter().enumerate() {
                    if mask[r_idx] {
                        let key: Vec<ValueKey> = cidxs.iter().map(|&ci| row[ci].value_key()).collect();
                        if !tf.tuples.contains(&key) {
                            mask[r_idx] = false;
                        }
                    }
                }
            }
        }

        // Effective relationships after USERELATIONSHIP / CROSSFILTER overrides
        let mut effective_rels: Vec<(usize, DaxRelationshipInput)> = Vec::with_capacity(self.relationships.len());
        let activated_pairs: Vec<(String, String)> = ctx
            .rel_overrides
            .iter()
            .filter(|o| o.activate == Some(true))
            .map(|o| (o.from_table.to_lowercase(), o.to_table.to_lowercase()))
            .collect();

        // Bug #3b (v0.12-D): o Power BI só permite UM relacionamento ATIVO
        // por par de tabelas. Um projeto salvo por uma versão antiga do
        // app pode ter chegado aqui com dois (ou mais) relacionamentos
        // marcados `is_active: true` no mesmo par — sem este dedupe, os
        // dois propagavam filtro ao mesmo tempo e a INTERSEÇÃO zerava
        // tudo (exatamente o "zera completamente" relatado). Mantém só o
        // primeiro (ordem de carga) ativo por par; os demais do mesmo par
        // viram efetivamente inativos nesta avaliação.
        let mut active_pairs_seen: std::collections::HashSet<(String, String)> = std::collections::HashSet::new();

        for (rel_idx, rel) in self.relationships.iter().enumerate() {
            let mut eff = rel.clone();
            let from_l = rel.from_table.to_lowercase();
            let to_l = rel.to_table.to_lowercase();

            // If USERELATIONSHIP activated another relationship between this same table pair, temporarily deactivate this one
            let pair_activated_elsewhere = activated_pairs
                .iter()
                .any(|(a, b)| (a == &from_l && b == &to_l) || (a == &to_l && b == &from_l));
            if pair_activated_elsewhere && eff.is_active {
                eff.is_active = false;
            }

            for ov in &ctx.rel_overrides {
                let fwd = ov.from_table.eq_ignore_ascii_case(&rel.from_table)
                    && ov.from_column.eq_ignore_ascii_case(&rel.from_column)
                    && ov.to_table.eq_ignore_ascii_case(&rel.to_table)
                    && ov.to_column.eq_ignore_ascii_case(&rel.to_column);
                let rev = ov.from_table.eq_ignore_ascii_case(&rel.to_table)
                    && ov.from_column.eq_ignore_ascii_case(&rel.to_column)
                    && ov.to_table.eq_ignore_ascii_case(&rel.from_table)
                    && ov.to_column.eq_ignore_ascii_case(&rel.from_column);
                if fwd || rev {
                    if let Some(act) = ov.activate {
                        eff.is_active = act;
                    }
                    if let Some(ref dir) = ov.direction {
                        if dir.eq_ignore_ascii_case("none") {
                            eff.is_active = false;
                        } else {
                            eff.cross_filter_direction = dir.clone();
                        }
                    }
                }
            }
            if eff.is_active {
                let pair_key = if from_l <= to_l { (from_l.clone(), to_l.clone()) } else { (to_l.clone(), from_l.clone()) };
                if !active_pairs_seen.insert(pair_key) {
                    // Já existe outro relacionamento ativo nesse par: esta
                    // entrada não propaga filtro nesta avaliação.
                    continue;
                }
                effective_rels.push((rel_idx, eff));
            }
        }

        // Propagate filters along relationships (1/to -> N/from always, and from -> to if bidirectional)
        // Track traversed relationships so a bidirectional edge never bounces propagated filters
        // backward from a sparse table (e.g. monthly opening balances) onto the calendar table.
        let mut queue: VecDeque<String> = ctx
            .filters
            .keys()
            .cloned()
            .chain(ctx.tuple_filters.iter().map(|tf| tf.table.clone()))
            .chain(ctx.range_filters.keys().cloned())
            .chain(ctx.rls_row_masks.keys().cloned())
            .collect();
        let mut used_rels: HashSet<usize> = HashSet::new();
        let mut hops = 0usize;
        while let Some(src_key) = queue.pop_front() {
            if hops > 64 {
                break;
            }
            hops += 1;

            for &(rel_idx, ref rel) in &effective_rels {
                if used_rels.contains(&rel_idx) {
                    continue;
                }
                let from_k = rel.from_table.to_lowercase();
                let to_k = rel.to_table.to_lowercase();

                // Bug #3c (v0.12-D): o lado "1" (dimensão) nem sempre é
                // `to_table` — um relacionamento "1:N" tem `from_table`
                // como o lado 1 (ex.: a UI/auto-detecção pode ter montado
                // `fromTable=dCalendario` quando dCalendario é quem tem
                // valores únicos). Antes este código assumia sempre
                // to=1/from=N, então um relacionamento importado ou criado
                // com a cardinalidade real "1:N" propagava filtro ao
                // contrário (ou não propagava nada), dando o "zera
                // completamente" relatado. Resolve o lado 1/"N" pela
                // cardinalidade de verdade, não pela posição from/to.
                let swapped = self.relationship_from_is_one.get(rel_idx).copied().unwrap_or(false);
                let (one_k, many_k, one_col_name, many_col_name): (String, String, &str, &str) = if swapped {
                    (from_k.clone(), to_k.clone(), rel.from_column.as_str(), rel.to_column.as_str())
                } else {
                    (to_k.clone(), from_k.clone(), rel.to_column.as_str(), rel.from_column.as_str())
                };

                // Dimensão (lado 1) -> Fato (lado N)
                if src_key == one_k {
                    if let (Some(one_tbl), Some(many_tbl)) =
                        (self.tables.get(&one_k), self.tables.get(&many_k))
                    {
                        if let (Some(one_col), Some(many_col)) = (
                            one_tbl.get_col_idx(one_col_name),
                            many_tbl.get_col_idx(many_col_name),
                        ) {
                            // Dimensão -> fato pode ser reaplicada sempre que a
                            // dimensão encolher de novo (máscaras só encolhem, então
                            // termina). Só a volta fato -> dimensão é marcada como
                            // usada, para evitar o "bounce-back" bidirecional.
                            let one_mask = &table_masks[&one_k];
                            let one_keys = self.column_keys(&one_k, one_tbl, one_col);
                            let allowed_keys: HashSet<&ValueKey> = one_keys
                                .iter()
                                .enumerate()
                                .filter(|(i, _)| one_mask[*i])
                                .map(|(_, k)| k)
                                .collect();
                            // v0.12 Frente B (paridade de agrupamento): um fato
                            // órfão (cuja chave não casa com NENHUMA linha da
                            // dimensão, visível ou não) pertence ao membro em
                            // branco virtual da dimensão — a mesma linha
                            // "(Em branco)" que o VertiPaq soma quando a
                            // relação 1:N tem chaves sem correspondência (ver
                            // SQLBI "Handling blank rows in Power BI"/"Invalid
                            // relationships": the blank row absorbs rows that
                            // don't have a corresponding dimension entry).
                            // Ele só fica VISÍVEL quando o membro em branco da
                            // dimensão também está — isto é, nenhum filtro
                            // direto/intervalo/tupla ativo na dimensão excluiria
                            // uma linha hipotética toda em branco.
                            let blank_member_visible = !rel.cardinality.eq_ignore_ascii_case("N:N") && self.blank_member_visible(&one_k, ctx);
                            let full_dim_keys: HashSet<&ValueKey> = if blank_member_visible {
                                one_keys.iter().collect()
                            } else {
                                HashSet::new()
                            };

                            let many_keys = self.column_keys(&many_k, many_tbl, many_col);
                            let many_mask = table_masks.get_mut(&many_k).unwrap();
                            let mut changed = false;
                            for (r_idx, k) in many_keys.iter().enumerate() {
                                if many_mask[r_idx] {
                                    let is_orphan = blank_member_visible && !full_dim_keys.contains(k);
                                    if !allowed_keys.contains(k) && !is_orphan {
                                        many_mask[r_idx] = false;
                                        changed = true;
                                    }
                                }
                            }
                            if changed {
                                queue.push_back(many_k.clone());
                            }
                        }
                    }
                }

                // Fato (lado N) -> Dimensão (lado 1) quando crossFilterDirection == "both",
                // ou sempre que a cardinalidade for "1:1" — no Power BI um
                // relacionamento 1:1 propaga filtro nos dois sentidos
                // SEMPRE, a direção do filtro cruzado não se aplica a ele.
                // v0.12.1 (fix): antes "1:1" caía no caminho padrão (só
                // dimensão -> fato), então editar a cardinalidade para 1:1
                // não tinha efeito nenhum no motor.
                let is_one_to_one = rel.cardinality.eq_ignore_ascii_case("1:1");
                if src_key == many_k && (rel.cross_filter_direction.eq_ignore_ascii_case("both") || is_one_to_one) {
                    if let (Some(many_tbl), Some(one_tbl)) =
                        (self.tables.get(&many_k), self.tables.get(&one_k))
                    {
                        if let (Some(many_col), Some(one_col)) = (
                            many_tbl.get_col_idx(many_col_name),
                            one_tbl.get_col_idx(one_col_name),
                        ) {
                            used_rels.insert(rel_idx);
                            let many_mask = &table_masks[&many_k];
                            let many_keys = self.column_keys(&many_k, many_tbl, many_col);
                            let allowed_keys: HashSet<&ValueKey> = many_keys
                                .iter()
                                .enumerate()
                                .filter(|(i, _)| many_mask[*i])
                                .map(|(_, k)| k)
                                .collect();

                            let one_keys = self.column_keys(&one_k, one_tbl, one_col);
                            let one_mask = table_masks.get_mut(&one_k).unwrap();
                            let mut changed = false;
                            for (r_idx, k) in one_keys.iter().enumerate() {
                                if one_mask[r_idx] && !allowed_keys.contains(k) {
                                    one_mask[r_idx] = false;
                                    changed = true;
                                }
                            }
                            if changed {
                                queue.push_back(one_k);
                            }
                        }
                    }
                }
            }
        }

        table_masks
    }

    pub fn evaluate_dax(&self, expression: &str, ctx: &FilterContext) -> Result<DaxValue, String> {
        // v0.11 Frente G: a fresh top-level evaluation starts a fresh window
        // partition cache (`evaluator::window`'s `WINDOW_PARTITION_CACHE`) —
        // see its doc comment. This keeps the cache's lifetime scoped to
        // exactly one query/measure evaluation, never leaking a cached
        // partition into an unrelated later evaluation.
        evaluator::window::clear_window_partition_cache();
        let ast = parser::parse_dax(expression)?;
        evaluator::evaluate_ast(&ast, self, ctx, &[], &HashMap::new())
    }
}

#[cfg(test)]
#[path = "tests_type_rules.rs"]
mod type_rule_tests;

#[cfg(test)]
#[path = "tests_propagation.rs"]
mod propagation_tests;

#[cfg(test)]
#[path = "tests_bench.rs"]
mod bench_tests;

#[cfg(test)]
#[path = "tests_membership_security.rs"]
mod membership_security_tests;

#[cfg(test)]
#[path = "tests_table_variables.rs"]
mod table_variable_tests;
