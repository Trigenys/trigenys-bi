//! v0.11 Frente A: differential tests — the same `NativeVisualQueryRequest`
//! run through `pushdown::try_pushdown` and through the plain DAX engine
//! (`query_planner::execute_visual_query`, no connection) must produce
//! identical `categories`/`series`/`summary_value` whenever pushdown
//! accepts the request; whenever it should reject (inactive/bidirectional
//! relationship, matrix/levels, legend), it must reject with `Err` and the
//! full-stack `execute_visual_query_with_conn` must still return the
//! correct DAX-engine result (`engine == "rust-native"`) — "não aproxime".

use super::*;
use crate::dax::query_planner::{
    execute_visual_query, execute_visual_query_with_conn, NativeGroupLevel, NativeVisualQueryRequest,
};
use crate::dax::{DaxMeasureInput, DaxModelSyncPayload, DaxRelationshipInput, DaxTableInput};
use std::collections::HashMap;
use std::sync::Mutex;

fn open_mem() -> Connection {
    Connection::open_in_memory().expect("open duckdb in-memory")
}

/// Builds a `DaxModel` whose tables are genuinely backed by DuckDB tables
/// (loaded through the same `duckdb_load::load_table_from_duckdb` production
/// uses), so the differential test compares pushdown and DAX against the
/// *same* physical data, not two hand-written fixtures that happen to agree.
fn build_model(
    conn: &Connection,
    tables: &[(&str, &str, &[Option<&str>])],
    relationships: Vec<DaxRelationshipInput>,
    measures: Vec<DaxMeasureInput>,
) -> DaxModel {
    let mut freshly = HashMap::new();
    let mut inputs = Vec::new();
    for (dax_name, duckdb_name, types) in tables {
        let decl: Vec<Option<String>> = types.iter().map(|o| o.map(str::to_string)).collect();
        let data = super::super::duckdb_load::load_table_from_duckdb(conn, duckdb_name, &decl)
            .unwrap_or_else(|e| panic!("load '{}': {}", duckdb_name, e));
        freshly.insert(duckdb_name.to_lowercase(), (1u64, data));
        inputs.push(DaxTableInput { calculation_group: None, 
            name: dax_name.to_string(),
            columns: vec![],
            rows: vec![],
            column_types: decl,
            duckdb_table: Some(duckdb_name.to_string()),
            sort_by_columns: Default::default(),
            ..Default::default()
        });
    }
    let mut model = DaxModel::new();
    model.sync_from_payload_with_duckdb(DaxModelSyncPayload { functions: vec![], tables: inputs, relationships, measures }, freshly);
    model
}

/// Base fixture: `dCategoria` (dimension) and `fVendas` (fact), one active
/// single-direction relationship, covering: a BLANK measure cell (NULL
/// `Valor`), a blank *dimension* member (`Nome` NULL and `Nome = ''`, which
/// must both bucket under "Sem dados"), a repeated value (DISTINCTCOUNT),
/// and an orphan fact row (`CategoriaId = 99`, no matching dimension row —
/// v0.12 Frente B: sums into the SAME "Sem dados" blank-member bucket as
/// the blank-`Nome` rows, per VertiPaq's documented handling of an
/// unmatched 1:N relationship key — see SQLBI "Handling blank rows in
/// Power BI" and dax.guide's notes on invalid relationships/
/// `ALLNOBLANKROW`; it no longer disappears as it used to).
fn base_fixture(conn: &Connection) -> DaxModel {
    conn.execute_batch(
        "CREATE TABLE dCategoria (Id INTEGER, Nome VARCHAR);
         INSERT INTO dCategoria VALUES (1, 'A'), (2, 'B'), (3, NULL), (4, '');
         CREATE TABLE fVendas (CategoriaId INTEGER, Valor DOUBLE);
         INSERT INTO fVendas VALUES
            (1, 100.0), (1, 50.0), (1, NULL),
            (2, 200.0), (2, 200.0),
            (3, 10.0), (4, 20.0),
            (99, 500.0);",
    )
    .expect("seed base fixture");

    build_model(
        conn,
        &[
            ("dCategoria", "dCategoria", &[Some("number"), Some("text")]),
            ("fVendas", "fVendas", &[Some("number"), Some("number")]),
        ],
        vec![DaxRelationshipInput {
            from_table: "fVendas".into(),
            from_column: "CategoriaId".into(),
            to_table: "dCategoria".into(),
            to_column: "Id".into(),
            cross_filter_direction: "single".into(),
            is_active: true, cardinality: "N:1".into(), }],
        vec![],
    )
}

fn req(visual_type: &str, x_axis: Option<&str>, y: &[&str], agg: Option<&str>) -> NativeVisualQueryRequest {
    NativeVisualQueryRequest {
        visual_id: "v1".into(),
        visual_type: visual_type.into(),
        table_id: "fVendas".into(),
        x_axis_field: x_axis.map(str::to_string),
        legend_field: None,
        y_axis_fields: y.iter().map(|s| s.to_string()).collect(),
        aggregation: agg.map(str::to_string),
        filters: vec![],
        ..Default::default()
    }
}

/// Asserts pushdown is accepted and matches the DAX engine bit-for-bit
/// (categories, series names+data, summary) for one request/aggregation.
fn assert_parity(model: &DaxModel, conn: &Connection, r: &NativeVisualQueryRequest, agg: &str) {
    let dax = execute_visual_query(model, r).expect("DAX path failed");
    let pd = try_pushdown(model, conn, r, agg, Instant::now())
        .unwrap_or_else(|e| panic!("pushdown rejected a request it should accept: {}", e));
    assert_eq!(pd.categories, dax.categories, "categories differ for agg={}", agg);
    assert_eq!(pd.series.len(), dax.series.len(), "series count differs for agg={}", agg);
    for (ps, ds) in pd.series.iter().zip(dax.series.iter()) {
        assert_eq!(ps.name, ds.name, "series name differs for agg={}", agg);
        assert_eq!(ps.data, ds.data, "series data differs for agg={} series={}", agg, ps.name);
    }
    assert_eq!(pd.summary_value, dax.summary_value, "summary differs for agg={}", agg);
    // Typed keys travel with the labels on both paths, so the frontend can
    // tell the blank member (null) from a real "Sem dados" text value.
    assert_eq!(pd.category_keys, dax.category_keys, "category_keys differ for agg={}", agg);
    assert_eq!(pd.engine, "duckdb");
}

#[test]
fn grouped_sum_matches_dax_with_blanks_blank_member_and_orphan_fk() {
    let conn = open_mem();
    let model = base_fixture(&conn);
    let r = req("column", Some("dCategoria.Nome"), &["Valor"], Some("SUM"));
    assert_parity(&model, &conn, &r, "SUM");
    let dax = execute_visual_query(&model, &r).unwrap();
    // A=150 (100+50, NULL skipped), B=400 (200+200), "Sem dados"=530
    // (10+20 from the two blank-Nome dim rows, PLUS the orphan Valor=500 —
    // v0.12 Frente B: Power BI attributes an unmatched 1:N relationship key
    // to the dimension's blank row instead of dropping it, so the total
    // (1080) still matches the unfiltered SUM(Valor) — see this fixture's
    // doc comment for the SQLBI/dax.guide citations).
    assert_eq!(dax.categories, vec!["Sem dados", "A", "B"]);
    assert_eq!(dax.series[0].data, vec![Some(530.0), Some(150.0), Some(400.0)]);
    let total: f64 = dax.series[0].data.iter().flatten().sum();
    assert_eq!(total, 1080.0, "visual total must match the unfiltered measure total");
}

/// v0.12 blank-protocol: a dimension can have a REAL row whose text is
/// literally "Sem dados" (the same string the engine uses as the
/// blank-member sentinel label). It must stay a category DISTINCT from the
/// orphan FK's blank bucket, each with its own TYPED key (the real row's
/// own string vs. `null` for the blank member) — never merged by matching
/// on the label text (see `query_planner.rs::collect_sorted_entries` /
/// `try_vectorized_star_group_agg`).
#[test]
fn real_sem_dados_text_category_stays_distinct_from_blank_member_key() {
    let conn = open_mem();
    conn.execute_batch(
        "CREATE TABLE dCategoria (Id INTEGER, Nome VARCHAR);
         INSERT INTO dCategoria VALUES (1, 'A'), (2, 'Sem dados');
         CREATE TABLE fVendas (CategoriaId INTEGER, Valor DOUBLE);
         INSERT INTO fVendas VALUES (1, 100.0), (2, 20.0), (99, 500.0);",
    )
    .expect("seed fixture");
    let model = build_model(
        &conn,
        &[
            ("dCategoria", "dCategoria", &[Some("number"), Some("text")]),
            ("fVendas", "fVendas", &[Some("number"), Some("number")]),
        ],
        vec![DaxRelationshipInput {
            from_table: "fVendas".into(),
            from_column: "CategoriaId".into(),
            to_table: "dCategoria".into(),
            to_column: "Id".into(),
            cross_filter_direction: "single".into(),
            is_active: true, cardinality: "N:1".into(), }],
        vec![],
    );
    let r = req("column", Some("dCategoria.Nome"), &["Valor"], Some("SUM"));
    assert_parity(&model, &conn, &r, "SUM");
    let dax = execute_visual_query(&model, &r).unwrap();

    let sem_dados_positions: Vec<usize> = dax
        .categories
        .iter()
        .enumerate()
        .filter(|(_, c)| *c == "Sem dados")
        .map(|(i, _)| i)
        .collect();
    assert_eq!(sem_dados_positions.len(), 2, "categories = {:?}", dax.categories);

    let keys: Vec<serde_json::Value> = sem_dados_positions.iter().map(|&i| dax.category_keys[i][0].clone()).collect();
    assert!(keys.contains(&serde_json::json!("Sem dados")), "chave tipada do valor real, got {:?}", keys);
    assert!(keys.contains(&serde_json::Value::Null), "chave null do membro em branco, got {:?}", keys);

    // Totais: linha real "Sem dados" (Id=2) = 20; bucket órfão (FK=99) = 500.
    let vals: Vec<Option<f64>> = sem_dados_positions.iter().map(|&i| dax.series[0].data[i]).collect();
    assert!(vals.contains(&Some(20.0)), "vals = {:?}", vals);
    assert!(vals.contains(&Some(500.0)), "vals = {:?}", vals);
}

#[test]
fn grouped_count_distinctcount_average_match_dax() {
    let conn = open_mem();
    let model = base_fixture(&conn);
    for (agg, expected_b) in [("COUNT", 2.0), ("DISTINCTCOUNT", 1.0), ("AVERAGE", 200.0)] {
        let r = req("column", Some("dCategoria.Nome"), &["Valor"], Some(agg));
        assert_parity(&model, &conn, &r, agg);
        let dax = execute_visual_query(&model, &r).unwrap();
        let b_idx = dax.categories.iter().position(|c| c == "B").unwrap();
        assert_eq!(dax.series[0].data[b_idx], Some(expected_b), "agg={}", agg);
    }
}

#[test]
fn card_and_multi_card_match_dax() {
    let conn = open_mem();
    let model = base_fixture(&conn);
    let card = req("card", None, &["Valor"], Some("SUM"));
    assert_parity(&model, &conn, &card, "SUM");
    let multi = req("multi-card", None, &["Valor"], Some("DISTINCTCOUNT"));
    assert_parity(&model, &conn, &multi, "DISTINCTCOUNT");
}

#[test]
fn filter_pushdown_matches_dax() {
    let conn = open_mem();
    let model = base_fixture(&conn);
    let mut r = req("column", Some("dCategoria.Nome"), &["Valor"], Some("SUM"));
    r.filters.push(crate::dax::NativeFilterInput {
        table_id: "dCategoria".into(),
        column: "Nome".into(),
        values: vec![serde_json::json!("A"), serde_json::json!("B")],
     ..Default::default() });
    assert_parity(&model, &conn, &r, "SUM");
    let dax = execute_visual_query(&model, &r).unwrap();
    assert_eq!(dax.categories, vec!["A", "B"]);
}

#[test]
fn calculate_simple_column_filter_measure_matches_dax() {
    let conn = open_mem();
    conn.execute_batch(
        "CREATE TABLE dCategoria (Id INTEGER, Nome VARCHAR);
         INSERT INTO dCategoria VALUES (1, 'A'), (2, 'B');
         CREATE TABLE fVendas (CategoriaId INTEGER, Valor DOUBLE, Regiao VARCHAR);
         INSERT INTO fVendas VALUES
            (1, 100.0, 'Norte'), (1, 50.0, 'Sul'),
            (2, 300.0, 'Norte'), (2, 10.0, 'Sul');",
    )
    .expect("seed calculate fixture");
    let model = build_model(
        &conn,
        &[
            ("dCategoria", "dCategoria", &[Some("number"), Some("text")]),
            ("fVendas", "fVendas", &[Some("number"), Some("number"), Some("text")]),
        ],
        vec![DaxRelationshipInput {
            from_table: "fVendas".into(),
            from_column: "CategoriaId".into(),
            to_table: "dCategoria".into(),
            to_column: "Id".into(),
            cross_filter_direction: "single".into(),
            is_active: true, cardinality: "N:1".into(), }],
        vec![DaxMeasureInput { name: "ValorNorte".into(),
            table_name: "fVendas".into(),
            formula: "CALCULATE(SUM(fVendas[Valor]), fVendas[Regiao] = \"Norte\")".into(), format_string: None }],
    );
    let r = req("column", Some("dCategoria.Nome"), &["ValorNorte"], Some("SUM"));
    assert_parity(&model, &conn, &r, "SUM");
    let dax = execute_visual_query(&model, &r).unwrap();
    assert_eq!(dax.categories, vec!["A", "B"]);
    assert_eq!(dax.series[0].data, vec![Some(100.0), Some(300.0)]);
}

#[test]
fn inactive_relationship_rejects_pushdown_and_dax_fallback_stays_correct() {
    let conn = open_mem();
    conn.execute_batch(
        "CREATE TABLE dCategoria (Id INTEGER, Nome VARCHAR);
         INSERT INTO dCategoria VALUES (1, 'A'), (2, 'B');
         CREATE TABLE fVendas (CategoriaId INTEGER, Valor DOUBLE);
         INSERT INTO fVendas VALUES (1, 100.0), (2, 200.0);",
    )
    .expect("seed inactive-rel fixture");
    let model = build_model(
        &conn,
        &[
            ("dCategoria", "dCategoria", &[Some("number"), Some("text")]),
            ("fVendas", "fVendas", &[Some("number"), Some("number")]),
        ],
        vec![DaxRelationshipInput {
            from_table: "fVendas".into(),
            from_column: "CategoriaId".into(),
            to_table: "dCategoria".into(),
            to_column: "Id".into(),
            cross_filter_direction: "single".into(),
            is_active: false, // <- the case under test
            cardinality: "N:1".into(),
        }],
        vec![],
    );
    let r = req("column", Some("dCategoria.Nome"), &["Valor"], Some("SUM"));
    let rejected = try_pushdown(&model, &conn, &r, "SUM", Instant::now());
    assert!(rejected.is_err(), "pushdown must reject an inactive relationship, not approximate it");

    let via_conn = execute_visual_query_with_conn(&model, &r, Some(&conn)).unwrap();
    let direct_dax = execute_visual_query(&model, &r).unwrap();
    assert_eq!(via_conn.engine, "rust-native");
    assert_eq!(via_conn.categories, direct_dax.categories);
    assert_eq!(via_conn.series[0].data, direct_dax.series[0].data);
}

#[test]
fn bidirectional_relationship_rejects_pushdown_and_dax_fallback_stays_correct() {
    let conn = open_mem();
    conn.execute_batch(
        "CREATE TABLE dCategoria (Id INTEGER, Nome VARCHAR);
         INSERT INTO dCategoria VALUES (1, 'A'), (2, 'B');
         CREATE TABLE fVendas (CategoriaId INTEGER, Valor DOUBLE);
         INSERT INTO fVendas VALUES (1, 100.0), (2, 200.0);",
    )
    .expect("seed bidirectional fixture");
    let model = build_model(
        &conn,
        &[
            ("dCategoria", "dCategoria", &[Some("number"), Some("text")]),
            ("fVendas", "fVendas", &[Some("number"), Some("number")]),
        ],
        vec![DaxRelationshipInput {
            from_table: "fVendas".into(),
            from_column: "CategoriaId".into(),
            to_table: "dCategoria".into(),
            to_column: "Id".into(),
            cross_filter_direction: "both".into(), // <- the case under test
            is_active: true, cardinality: "N:1".into(), }],
        vec![],
    );
    let r = req("column", Some("dCategoria.Nome"), &["Valor"], Some("SUM"));
    assert!(try_pushdown(&model, &conn, &r, "SUM", Instant::now()).is_err());

    let via_conn = execute_visual_query_with_conn(&model, &r, Some(&conn)).unwrap();
    let direct_dax = execute_visual_query(&model, &r).unwrap();
    assert_eq!(via_conn.engine, "rust-native");
    assert_eq!(via_conn.categories, direct_dax.categories);
    assert_eq!(via_conn.series[0].data, direct_dax.series[0].data);
}

#[test]
fn matrix_rows_and_category_levels_reject_pushdown_and_dax_fallback_stays_correct() {
    let conn = open_mem();
    let model = base_fixture(&conn);

    let mut matrix_req = req("matrix", Some("dCategoria.Nome"), &["Valor"], Some("SUM"));
    matrix_req.matrix_rows = vec![NativeGroupLevel { field: "dCategoria.Nome".into(), date_part: None }];
    assert!(try_pushdown(&model, &conn, &matrix_req, "SUM", Instant::now()).is_err());
    let via_conn = execute_visual_query_with_conn(&model, &matrix_req, Some(&conn)).unwrap();
    let direct_dax = execute_visual_query(&model, &matrix_req).unwrap();
    assert_eq!(via_conn.engine, "rust-native");
    assert_eq!(via_conn.matrix.map(|m| m.rows.len()), direct_dax.matrix.map(|m| m.rows.len()));

    let mut levels_req = req("column", None, &["Valor"], Some("SUM"));
    levels_req.category_levels = vec![NativeGroupLevel { field: "dCategoria.Nome".into(), date_part: None }];
    assert!(try_pushdown(&model, &conn, &levels_req, "SUM", Instant::now()).is_err());
    let via_conn2 = execute_visual_query_with_conn(&model, &levels_req, Some(&conn)).unwrap();
    let direct_dax2 = execute_visual_query(&model, &levels_req).unwrap();
    assert_eq!(via_conn2.engine, "rust-native");
    assert_eq!(via_conn2.categories, direct_dax2.categories);
}

/// `VETROBI_PUSHDOWN=0` disables the module; any other value (or unset)
/// leaves it enabled. Serialized with a process-wide mutex since env vars
/// are process-global and this is the only test touching this one.
static ENV_GUARD: Mutex<()> = Mutex::new(());

#[test]
fn env_flag_disables_pushdown_both_paths_covered() {
    let _guard = ENV_GUARD.lock().unwrap_or_else(|e| e.into_inner());
    let conn = open_mem();
    let model = base_fixture(&conn);
    let r = req("column", Some("dCategoria.Nome"), &["Valor"], Some("SUM"));

    std::env::remove_var("VETROBI_PUSHDOWN");
    assert!(pushdown_enabled());
    let on = execute_visual_query_with_conn(&model, &r, Some(&conn)).unwrap();
    assert_eq!(on.engine, "duckdb");

    std::env::set_var("VETROBI_PUSHDOWN", "0");
    assert!(!pushdown_enabled());
    let off = execute_visual_query_with_conn(&model, &r, Some(&conn)).unwrap();
    assert_eq!(off.engine, "rust-native");
    assert_eq!(off.categories, on.categories);
    assert_eq!(off.series[0].data, on.series[0].data);

    std::env::remove_var("VETROBI_PUSHDOWN");
}

// ---------------------------------------------------------------------------
// v0.11 Frente H (Rodada 2): confirms/fixes the Rodada 1 pushdown-vs-DAX
// divergences raised in the review. Each test below targets exactly one
// item from the brief.
// ---------------------------------------------------------------------------

/// Item (a): text comparisons are case/trim-insensitive in DAX
/// (`DaxValue::value_key`'s `Text` branch) — a visual filter value typed in
/// a different case than the stored data must still match, in both engines.
#[test]
fn text_filter_is_case_insensitive_like_dax() {
    let conn = open_mem();
    let model = base_fixture(&conn);
    let mut r = req("column", Some("dCategoria.Nome"), &["Valor"], Some("SUM"));
    // Stored value is "A"; the filter is typed lowercase, like a user
    // retyping a slicer selection or a bookmark captured with different casing.
    r.filters.push(crate::dax::NativeFilterInput {
        table_id: "dCategoria".into(),
        column: "Nome".into(),
        values: vec![serde_json::json!("a")],
        operator: None,
    });
    assert_parity(&model, &conn, &r, "SUM");
    let dax = execute_visual_query(&model, &r).unwrap();
    assert_eq!(dax.categories, vec!["A"], "lowercase filter value must still match the stored 'A'");
    assert_eq!(dax.series[0].data, vec![Some(150.0)]);
}

/// Item (b): a genuinely BLANK (NULL) key on both sides of a relationship
/// matches in DAX's relationship propagation (`ValueKey::Blank` is a normal
/// matchable key, not specially excluded) — a plain SQL `=` join would drop
/// that pairing since `NULL = NULL` is unknown in SQL.
#[test]
fn blank_matches_blank_across_the_relationship() {
    let conn = open_mem();
    conn.execute_batch(
        "CREATE TABLE dCategoria (Id INTEGER, Nome VARCHAR);
         INSERT INTO dCategoria VALUES (1, 'A'), (NULL, 'SemChave');
         CREATE TABLE fVendas (CategoriaId INTEGER, Valor DOUBLE);
         INSERT INTO fVendas VALUES (1, 100.0), (NULL, 999.0);",
    )
    .expect("seed blank-key fixture");
    let model = build_model(
        &conn,
        &[
            ("dCategoria", "dCategoria", &[Some("number"), Some("text")]),
            ("fVendas", "fVendas", &[Some("number"), Some("number")]),
        ],
        vec![DaxRelationshipInput {
            from_table: "fVendas".into(),
            from_column: "CategoriaId".into(),
            to_table: "dCategoria".into(),
            to_column: "Id".into(),
            cross_filter_direction: "single".into(),
            is_active: true, cardinality: "N:1".into(), }],
        vec![],
    );
    let r = req("column", Some("dCategoria.Nome"), &["Valor"], Some("SUM"));
    assert_parity(&model, &conn, &r, "SUM");
    let dax = execute_visual_query(&model, &r).unwrap();
    // The blank FK (999.0) must land under the dimension's own blank-keyed
    // row ("SemChave"), not get dropped or bucketed as a generic orphan.
    let idx = dax.categories.iter().position(|c| c == "SemChave").expect("SemChave category present");
    assert_eq!(dax.series[0].data[idx], Some(999.0));
}

/// Items (c)/(d): COUNT/COUNTROWS/DISTINCTCOUNT return BLANK, not 0, for a
/// dimension member with no matching fact rows at all — Power BI drops that
/// member from the visual (`dax.guide`: "If the table has no rows, COUNTROWS
/// returns BLANK, not 0"), exactly the rule `query_planner::execute_grouped`
/// already uses to drop any-value-blank rows after fetch.
#[test]
fn count_family_is_blank_not_zero_for_member_without_facts() {
    let conn = open_mem();
    conn.execute_batch(
        "CREATE TABLE dCategoria (Id INTEGER, Nome VARCHAR);
         INSERT INTO dCategoria VALUES (1, 'A'), (2, 'SemVendas');
         CREATE TABLE fVendas (CategoriaId INTEGER, Valor DOUBLE);
         INSERT INTO fVendas VALUES (1, 100.0), (1, 50.0);",
    )
    .expect("seed no-facts fixture");
    let model = build_model(
        &conn,
        &[
            ("dCategoria", "dCategoria", &[Some("number"), Some("text")]),
            ("fVendas", "fVendas", &[Some("number"), Some("number")]),
        ],
        vec![DaxRelationshipInput {
            from_table: "fVendas".into(),
            from_column: "CategoriaId".into(),
            to_table: "dCategoria".into(),
            to_column: "Id".into(),
            cross_filter_direction: "single".into(),
            is_active: true, cardinality: "N:1".into(), }],
        vec![],
    );
    for agg in ["COUNT", "DISTINCTCOUNT"] {
        let r = req("column", Some("dCategoria.Nome"), &["Valor"], Some(agg));
        assert_parity(&model, &conn, &r, agg);
        let dax = execute_visual_query(&model, &r).unwrap();
        // "SemVendas" must have disappeared from the visual entirely (BLANK
        // dropped, like every other blank-value row), not show up as 0.
        assert!(!dax.categories.contains(&"SemVendas".to_string()), "agg={} should drop the member without facts", agg);
    }
}

/// Item (e): `DISTINCTCOUNT` counts a stored BLANK as one of its distinct
/// values (`dax.guide/DISTINCTCOUNT`), unlike plain SQL `COUNT(DISTINCT
/// col)` which drops `NULL`s.
#[test]
fn distinctcount_counts_blank_as_a_value() {
    let conn = open_mem();
    conn.execute_batch(
        "CREATE TABLE dCategoria (Id INTEGER, Nome VARCHAR);
         INSERT INTO dCategoria VALUES (1, 'A');
         CREATE TABLE fVendas (CategoriaId INTEGER, Valor DOUBLE);
         INSERT INTO fVendas VALUES (1, 100.0), (1, 100.0), (1, NULL);",
    )
    .expect("seed distinctcount-blank fixture");
    let model = build_model(
        &conn,
        &[
            ("dCategoria", "dCategoria", &[Some("number"), Some("text")]),
            ("fVendas", "fVendas", &[Some("number"), Some("number")]),
        ],
        vec![DaxRelationshipInput {
            from_table: "fVendas".into(),
            from_column: "CategoriaId".into(),
            to_table: "dCategoria".into(),
            to_column: "Id".into(),
            cross_filter_direction: "single".into(),
            is_active: true, cardinality: "N:1".into(), }],
        vec![],
    );
    let r = req("column", Some("dCategoria.Nome"), &["Valor"], Some("DISTINCTCOUNT"));
    assert_parity(&model, &conn, &r, "DISTINCTCOUNT");
    let dax = execute_visual_query(&model, &r).unwrap();
    // Distinct values are {100, BLANK} = 2, not 1 (which plain `COUNT(DISTINCT)` would give).
    assert_eq!(dax.series[0].data, vec![Some(2.0)]);
}

/// Item (f): `CALCULATE`'s filter argument *replaces* the context filter on
/// the same column; it never intersects with an outer (visual-level) filter
/// on that column. Pushdown's shared `WHERE` can't express a per-series
/// override, so it must reject and fall back to the (correct) DAX engine.
#[test]
fn calculate_filter_overriding_outer_filter_falls_back_to_dax() {
    let conn = open_mem();
    conn.execute_batch(
        "CREATE TABLE dCategoria (Id INTEGER, Nome VARCHAR);
         INSERT INTO dCategoria VALUES (1, 'A'), (2, 'B');
         CREATE TABLE fVendas (CategoriaId INTEGER, Valor DOUBLE, Regiao VARCHAR);
         INSERT INTO fVendas VALUES
            (1, 100.0, 'Norte'), (1, 50.0, 'Sul'),
            (2, 300.0, 'Norte'), (2, 10.0, 'Sul');",
    )
    .expect("seed override fixture");
    let model = build_model(
        &conn,
        &[
            ("dCategoria", "dCategoria", &[Some("number"), Some("text")]),
            ("fVendas", "fVendas", &[Some("number"), Some("number"), Some("text")]),
        ],
        vec![DaxRelationshipInput {
            from_table: "fVendas".into(),
            from_column: "CategoriaId".into(),
            to_table: "dCategoria".into(),
            to_column: "Id".into(),
            cross_filter_direction: "single".into(),
            is_active: true, cardinality: "N:1".into(), }],
        vec![DaxMeasureInput { name: "ValorSul".into(),
            table_name: "fVendas".into(),
            formula: "CALCULATE(SUM(fVendas[Valor]), fVendas[Regiao] = \"Sul\")".into(), format_string: None }],
    );
    // The visual itself is filtered to Regiao=Norte, but the measure's own
    // CALCULATE(..., Regiao="Sul") must override that, not AND with it.
    let mut r = req("column", Some("dCategoria.Nome"), &["ValorSul"], Some("SUM"));
    r.filters.push(crate::dax::NativeFilterInput {
        table_id: "fVendas".into(),
        column: "Regiao".into(),
        values: vec![serde_json::json!("Norte")],
        operator: None,
    });
    assert!(
        try_pushdown(&model, &conn, &r, "SUM", Instant::now()).is_err(),
        "pushdown must refuse to intersect a CALCULATE filter with an outer filter on the same column"
    );
    let via_conn = execute_visual_query_with_conn(&model, &r, Some(&conn)).unwrap();
    let direct_dax = execute_visual_query(&model, &r).unwrap();
    assert_eq!(via_conn.engine, "rust-native");
    assert_eq!(via_conn.series[0].data, direct_dax.series[0].data);
    // Sul total per category, unaffected by the outer Norte filter.
    assert_eq!(direct_dax.series[0].data, vec![Some(50.0), Some(10.0)]);
}

/// Item (g): aggregating a column that lives on a *dimension* table (not
/// the fact) fans out through the `LEFT JOIN` — each dimension row gets
/// physically repeated once per matching fact row, so `SUM` over it would
/// multiply by the fact row count instead of reading the dimension's own
/// single value. Pushdown must reject this shape outright.
#[test]
fn aggregating_a_dimension_column_falls_back_to_dax() {
    let conn = open_mem();
    conn.execute_batch(
        "CREATE TABLE dCategoria (Id INTEGER, Nome VARCHAR, Meta DOUBLE);
         INSERT INTO dCategoria VALUES (1, 'A', 10.0), (2, 'B', 20.0);
         CREATE TABLE fVendas (CategoriaId INTEGER, Valor DOUBLE);
         INSERT INTO fVendas VALUES (1, 100.0), (1, 50.0), (1, 25.0), (2, 200.0);",
    )
    .expect("seed dim-column fixture");
    let model = build_model(
        &conn,
        &[
            ("dCategoria", "dCategoria", &[Some("number"), Some("text"), Some("number")]),
            ("fVendas", "fVendas", &[Some("number"), Some("number")]),
        ],
        vec![DaxRelationshipInput {
            from_table: "fVendas".into(),
            from_column: "CategoriaId".into(),
            to_table: "dCategoria".into(),
            to_column: "Id".into(),
            cross_filter_direction: "single".into(),
            is_active: true, cardinality: "N:1".into(), }],
        vec![],
    );
    // Grouped by category, but the y-field ("Meta") lives on the dimension,
    // not the fact — category "A" has 3 matching fact rows, so a naive
    // `SUM(b0.Meta)` over `dim LEFT JOIN fact` would read 10*3=30 instead of 10.
    let r = req("column", Some("dCategoria.Nome"), &["dCategoria.Meta"], Some("SUM"));
    assert!(
        try_pushdown(&model, &conn, &r, "SUM", Instant::now()).is_err(),
        "pushdown must refuse to aggregate a dimension column under a fact join"
    );
    let via_conn = execute_visual_query_with_conn(&model, &r, Some(&conn)).unwrap();
    let direct_dax = execute_visual_query(&model, &r).unwrap();
    assert_eq!(via_conn.engine, "rust-native");
    assert_eq!(via_conn.series[0].data, direct_dax.series[0].data);
    assert_eq!(direct_dax.series[0].data, vec![Some(10.0), Some(20.0)], "no fan-out by the fact join");
}

/// Item (h): a `between` range filter (segmentador "Entre") is an inclusive
/// range, not a 2-value `IN` list — `VisualCard.tsx`'s request-building code
/// used to flatten `{operator: "between", value: [lo, hi]}` into an IN list
/// of exactly the two endpoints, losing everything strictly between them.
#[test]
fn between_filter_is_an_inclusive_range_not_a_two_value_in_list() {
    let conn = open_mem();
    let model = base_fixture(&conn);
    let mut r = req("column", Some("dCategoria.Nome"), &["Valor"], Some("SUM"));
    // fVendas.Valor has 100, 50, NULL, 200, 200, 10, 20, 500 — between
    // {60, 250} should keep 100 and 200/200 (strictly between the two
    // endpoints), which a naive IN(60, 250) list would miss entirely.
    r.filters.push(crate::dax::NativeFilterInput {
        table_id: "fVendas".into(),
        column: "Valor".into(),
        values: vec![serde_json::json!(60), serde_json::json!(250)],
        operator: Some("between".into()),
    });
    assert_parity(&model, &conn, &r, "SUM");
    let dax = execute_visual_query(&model, &r).unwrap();
    assert_eq!(dax.categories, vec!["A", "B"]);
    assert_eq!(dax.series[0].data, vec![Some(100.0), Some(400.0)]);
}

/// Item (i): a measure that references itself (directly or transitively)
/// must raise a DAX error, not blow the native call stack.
#[test]
fn circular_measure_reference_errors_instead_of_overflowing_stack() {
    let conn = open_mem();
    conn.execute_batch("CREATE TABLE fVendas (Valor DOUBLE); INSERT INTO fVendas VALUES (1.0);")
        .expect("seed circular-measure fixture");
    let model = build_model(
        &conn,
        &[("fVendas", "fVendas", &[Some("number")])],
        vec![],
        vec![
            DaxMeasureInput { name: "A".into(), table_name: "fVendas".into(), formula: "[B] + 1".into(), format_string: None },
            DaxMeasureInput { name: "B".into(), table_name: "fVendas".into(), formula: "[A] + 1".into(), format_string: None },
        ],
    );
    let ctx = crate::dax::build_filter_context(&[], &model);
    let err = model.evaluate_dax("[A]", &ctx).expect_err("mutually circular measures must error, not overflow");
    assert!(err.to_lowercase().contains("circular"), "error should name the cycle, got: {}", err);
}

// ---------------------------------------------------------------------------
// v0.12 Frente B: paridade de agrupamento — membro em branco para fatos
// órfãos, e agrupamento de texto sem diferenciar maiúsculas/minúsculas.
// ---------------------------------------------------------------------------

/// Item 2 (agrupamento sem diferenciar caixa): a dimension column whose
/// values differ only by case ("Norte"/"norte"/"NORTE") must fold into ONE
/// DAX group, labelled with whichever casing was loaded FIRST — VertiPaq's
/// documented behavior (dax.guide / SQLBI: text comparisons, including
/// `VALUES`/`DISTINCT`/`GROUP BY`, are case-insensitive but accent-sensitive;
/// the display label is the first value encountered in load order). Pushdown
/// can't give that same "first loaded" guarantee through a plain SQL
/// aggregate, so it must reject this request (see `join::Joiner::text_case_collision`
/// and `pushdown::try_pushdown`'s guard) and fall back to the DAX engine,
/// never approximate with e.g. `MIN()`.
#[test]
fn case_insensitive_grouping_folds_to_one_member_and_pushdown_falls_back() {
    let conn = open_mem();
    conn.execute_batch(
        "CREATE TABLE dRegiao (Id INTEGER, Nome VARCHAR);
         INSERT INTO dRegiao VALUES (1, 'Norte'), (2, 'norte'), (3, 'Sul'), (4, 'NORTE');
         CREATE TABLE fVendas (RegiaoId INTEGER, Valor DOUBLE);
         INSERT INTO fVendas VALUES (1, 10.0), (2, 20.0), (3, 5.0), (4, 40.0);",
    )
    .expect("seed case-fold fixture");
    let model = build_model(
        &conn,
        &[
            ("dRegiao", "dRegiao", &[Some("number"), Some("text")]),
            ("fVendas", "fVendas", &[Some("number"), Some("number")]),
        ],
        vec![DaxRelationshipInput {
            from_table: "fVendas".into(),
            from_column: "RegiaoId".into(),
            to_table: "dRegiao".into(),
            to_column: "Id".into(),
            cross_filter_direction: "single".into(),
            is_active: true, cardinality: "N:1".into(), }],
        vec![],
    );
    let r = req("column", Some("dRegiao.Nome"), &["Valor"], Some("SUM"));

    // Pushdown must refuse (case collision on the grouping column) rather
    // than silently pick the wrong label.
    assert!(
        try_pushdown(&model, &conn, &r, "SUM", Instant::now()).is_err(),
        "pushdown must reject a grouping column with case-folded duplicates"
    );

    // The DAX engine folds Id 1/2/4 (Norte/norte/NORTE) into one member,
    // labelled "Norte" (the first loaded, Id=1), summing 10+20+40=70; Sul
    // stays separate at 5.
    let via_conn = execute_visual_query_with_conn(&model, &r, Some(&conn)).unwrap();
    assert_eq!(via_conn.engine, "rust-native", "falls back to the DAX engine");
    assert_eq!(via_conn.categories, vec!["Norte", "Sul"]);
    assert_eq!(via_conn.series[0].data, vec![Some(70.0), Some(5.0)]);
}

/// Item 2, relationship side: a fact FK "ABC" must match a dimension key
/// "abc" (case-insensitive, like every other key comparison in this
/// engine's `ValueKey::Text`), but accents are NOT folded ("é" stays
/// distinct from "e") — dax.guide: DAX string comparisons are
/// case-insensitive, culture-aware, but not accent-insensitive. Also
/// exercises item 1 (blank member for orphans): 'é' matches no dimension
/// key at all (it's distinct from 'e') and so sums into "Sem dados".
#[test]
fn relationship_key_matches_case_insensitively_but_not_accent_insensitively() {
    let conn = open_mem();
    conn.execute_batch(
        "CREATE TABLE dCategoria (Codigo VARCHAR, Nome VARCHAR);
         INSERT INTO dCategoria VALUES ('abc', 'Alfa'), ('xyz', 'Zeta'), ('e', 'Vogal E');
         CREATE TABLE fVendas (Codigo VARCHAR, Valor DOUBLE);
         INSERT INTO fVendas VALUES ('ABC', 10.0), ('abc', 5.0), ('XYZ', 7.0), ('é', 3.0);",
    )
    .expect("seed case/accent fixture");
    let model = build_model(
        &conn,
        &[
            ("dCategoria", "dCategoria", &[Some("text"), Some("text")]),
            ("fVendas", "fVendas", &[Some("text"), Some("number")]),
        ],
        vec![DaxRelationshipInput {
            from_table: "fVendas".into(),
            from_column: "Codigo".into(),
            to_table: "dCategoria".into(),
            to_column: "Codigo".into(),
            cross_filter_direction: "single".into(),
            is_active: true, cardinality: "N:1".into(), }],
        vec![],
    );
    let r = req("column", Some("dCategoria.Nome"), &["Valor"], Some("SUM"));

    // The fact table's own "Codigo" column has both "ABC" and "abc" — a
    // real per-table case collision on the join key — so pushdown's own
    // guard correctly rejects this one too (consistent with the fallback
    // tests above); the DAX engine is what's actually under test here.
    let dax = execute_visual_query(&model, &r).unwrap();
    // "Alfa" sums the ABC + abc fact rows (10+5=15, case-insensitive FK
    // match); "Zeta" sums XYZ + xyz (7.0); 'é' matches NO dimension key at
    // all (it must NOT fold onto the dimension's 'e' row — accents are
    // never ignored) so it's a genuine orphan, summed into the dimension's
    // blank member "Sem dados" (3.0) per item 1's blank-row behavior —
    // "Vogal E" never gets a fact row and so never appears (no y-value).
    assert_eq!(dax.categories, vec!["Sem dados", "Alfa", "Zeta"]);
    assert_eq!(dax.series[0].data, vec![Some(3.0), Some(15.0), Some(7.0)]);
    let via_conn = execute_visual_query_with_conn(&model, &r, Some(&conn)).unwrap();
    assert_eq!(via_conn.engine, "rust-native", "pushdown must reject the case-colliding join key");
    assert_eq!(via_conn.categories, dax.categories);
    assert_eq!(via_conn.series[0].data, dax.series[0].data);
}

/// Item 1, generic (non-star-fast-path) engine: the per-category
/// `collect_sorted_entries` fallback loop (exercised here via a SECOND
/// relationship in the model, which makes `try_vectorized_star_group_agg`
/// bail out per its own narrow-scope contract) must ALSO attribute an
/// orphan fact row to "Sem dados", not just the star fast path/pushdown.
#[test]
fn generic_engine_path_also_attributes_orphans_to_blank_member() {
    let mut model = crate::dax::DaxModel::new();
    model.sync_from_payload(crate::dax::DaxModelSyncPayload { functions: vec![],
        tables: vec![
            crate::dax::DaxTableInput { calculation_group: None, 
                name: "dCategoria".into(),
                columns: vec!["Id".into(), "Nome".into()],
                rows: vec![
                    [("Id".to_string(), serde_json::json!(1)), ("Nome".to_string(), serde_json::json!("A"))]
                        .into_iter()
                        .collect(),
                    [("Id".to_string(), serde_json::json!(2)), ("Nome".to_string(), serde_json::json!("B"))]
                        .into_iter()
                        .collect(),
                ],
                column_types: vec![Some("number".into()), Some("text".into())],
                ..Default::default()
            },
            crate::dax::DaxTableInput { calculation_group: None, 
                name: "dOutra".into(),
                columns: vec!["Id".into()],
                rows: vec![[("Id".to_string(), serde_json::json!(1))].into_iter().collect()],
                column_types: vec![Some("number".into())],
                ..Default::default()
            },
            crate::dax::DaxTableInput { calculation_group: None, 
                name: "fVendas".into(),
                columns: vec!["CategoriaId".into(), "OutraId".into(), "Valor".into()],
                rows: vec![
                    [
                        ("CategoriaId".to_string(), serde_json::json!(1)),
                        ("OutraId".to_string(), serde_json::json!(1)),
                        ("Valor".to_string(), serde_json::json!(100.0)),
                    ]
                    .into_iter()
                    .collect(),
                    // Orphan: CategoriaId=99 matches no dCategoria row.
                    [
                        ("CategoriaId".to_string(), serde_json::json!(99)),
                        ("OutraId".to_string(), serde_json::json!(1)),
                        ("Valor".to_string(), serde_json::json!(500.0)),
                    ]
                    .into_iter()
                    .collect(),
                ],
                column_types: vec![Some("number".into()), Some("number".into()), Some("number".into())],
                ..Default::default()
            },
        ],
        relationships: vec![
            DaxRelationshipInput {
                from_table: "fVendas".into(),
                from_column: "CategoriaId".into(),
                to_table: "dCategoria".into(),
                to_column: "Id".into(),
                cross_filter_direction: "single".into(),
                is_active: true, cardinality: "N:1".into(), },
            // A second relationship, so `try_vectorized_star_group_agg`
            // bails out (its contract is EXACTLY one relationship) and the
            // generic `collect_sorted_entries`/`get_visible_row_indices`
            // path is the one actually exercised by this test.
            DaxRelationshipInput {
                from_table: "fVendas".into(),
                from_column: "OutraId".into(),
                to_table: "dOutra".into(),
                to_column: "Id".into(),
                cross_filter_direction: "single".into(),
                is_active: true, cardinality: "N:1".into(), },
        ],
        measures: vec![],
    });
    let r = req("column", Some("dCategoria.Nome"), &["Valor"], Some("SUM"));
    let result = execute_visual_query(&model, &r).unwrap();
    assert_eq!(result.categories, vec!["Sem dados", "A"]);
    assert_eq!(result.series[0].data, vec![Some(500.0), Some(100.0)]);
}
