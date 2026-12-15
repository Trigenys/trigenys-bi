use serde_json::Value as JsonValue;
    use super::*;
    use serde_json::json;

    fn rows(cols: &[&str], data: &[&[serde_json::Value]]) -> Vec<serde_json::Map<String, JsonValue>> {
        data.iter()
            .map(|r| cols.iter().zip(r.iter()).map(|(c, v)| (c.to_string(), v.clone())).collect())
            .collect()
    }

    /// Floco de neve: f_Vendas -> d_Produto -> d_Categoria. Com filtro em
    /// d_Categoria E em d_Produto, a ordem de processamento vinha da iteração
    /// de HashMap (semente aleatória): se d_Produto saía primeiro, a aresta
    /// Produto->Vendas era marcada como usada e o filtro de Categoria, ao chegar
    /// depois em d_Produto, nunca descia até a fato.
    fn snowflake() -> DaxModel {
        let mut m = DaxModel::new();
        m.sync_from_payload(DaxModelSyncPayload { functions: vec![],
            tables: vec![
                DaxTableInput { calculation_group: None,  column_format_strings: Default::default(), duckdb_table: None,
                    name: "d_Categoria".into(),
                    columns: vec!["CatID".into(), "Nome".into()],
                    rows: rows(&["CatID", "Nome"], &[&[json!(1), json!("A")], &[json!(2), json!("B")]]),
                    column_types: vec![],
                    sort_by_columns: Default::default(), is_calculated: false, expression: None, calculated_columns: ::std::collections::HashMap::new() 
                },
                DaxTableInput { calculation_group: None,  column_format_strings: Default::default(), duckdb_table: None,
                    name: "d_Produto".into(),
                    columns: vec!["ProdID".into(), "CatID".into(), "Cor".into()],
                    rows: rows(
                        &["ProdID", "CatID", "Cor"],
                        &[
                            &[json!(10), json!(1), json!("azul")],
                            &[json!(11), json!(2), json!("azul")],
                            &[json!(12), json!(1), json!("verde")],
                        ],
                    ),
                    column_types: vec![],
                    sort_by_columns: Default::default(), is_calculated: false, expression: None, calculated_columns: ::std::collections::HashMap::new() 
                },
                DaxTableInput { calculation_group: None,  column_format_strings: Default::default(), duckdb_table: None,
                    name: "f_Vendas".into(),
                    columns: vec!["ProdID".into(), "Valor".into()],
                    rows: rows(
                        &["ProdID", "Valor"],
                        &[&[json!(10), json!(1)], &[json!(11), json!(10)], &[json!(12), json!(100)]],
                    ),
                    column_types: vec![],
                    sort_by_columns: Default::default(), is_calculated: false, expression: None, calculated_columns: ::std::collections::HashMap::new() 
                },
            ],
            relationships: vec![
                DaxRelationshipInput {
                    from_table: "f_Vendas".into(),
                    from_column: "ProdID".into(),
                    to_table: "d_Produto".into(),
                    to_column: "ProdID".into(),
                    cross_filter_direction: "single".into(),
                    is_active: true, cardinality: "N:1".into(), },
                DaxRelationshipInput {
                    from_table: "d_Produto".into(),
                    from_column: "CatID".into(),
                    to_table: "d_Categoria".into(),
                    to_column: "CatID".into(),
                    cross_filter_direction: "single".into(),
                    is_active: true, cardinality: "N:1".into(), },
            ],
            measures: vec![],
        });
        m
    }

    #[test]
    fn snowflake_propagation_is_order_independent() {
        for _ in 0..64 {
            let model = snowflake();
            let ctx = build_filter_context(
                &[
                    NativeFilterInput { table_id: "d_Categoria".into(), column: "Nome".into(), values: vec![json!("A")], ..Default::default() },
                    NativeFilterInput { table_id: "d_Produto".into(), column: "Cor".into(), values: vec![json!("azul")], ..Default::default() },
                ],
                &model,
            );
            // Só o produto 10 é categoria A e azul.
            let v = model.evaluate_dax("SUM(f_Vendas[Valor])", &ctx).unwrap();
            assert_eq!(v, DaxValue::Integer(1));
        }
    }

    /// Bug #3b (v0.12-D): reproduz o cenário do Luis — dCalendario e
    /// fAberturas acabam com DOIS relacionamentos ATIVOS ao mesmo tempo
    /// (ex.: Data<->Data e Mês/Ano<->Mês/Ano), estado que uma versão
    /// antiga do app deixava salvar. Sem o dedupe por par de tabelas, os
    /// dois propagavam filtro simultaneamente e a interseção zerava o
    /// total sempre que o mês filtrado tinha uma data que não batia
    /// exatamente nos dois relacionamentos ao mesmo tempo (aqui: nenhum
    /// filtro aplicado já deveria somar tudo, e soma mesmo assim).
    #[test]
    fn duplicate_active_relationships_same_pair_do_not_zero_the_total() {
        let mut model = DaxModel::new();
        model.sync_from_payload(DaxModelSyncPayload { functions: vec![],
            tables: vec![
                DaxTableInput {
                    calculation_group: None, column_format_strings: Default::default(), duckdb_table: None,
                    name: "dCalendario".into(),
                    columns: vec!["Data".into(), "MesAno".into()],
                    rows: rows(
                        &["Data", "MesAno"],
                        &[
                            &[json!("2026-01-01"), json!("Jan/2026")],
                            &[json!("2026-02-01"), json!("Fev/2026")],
                        ],
                    ),
                    column_types: vec![],
                    sort_by_columns: Default::default(), is_calculated: false, expression: None, calculated_columns: ::std::collections::HashMap::new(),
                },
                DaxTableInput {
                    calculation_group: None, column_format_strings: Default::default(), duckdb_table: None,
                    name: "fAberturas".into(),
                    columns: vec!["Data".into(), "MesAno".into(), "Valor".into()],
                    rows: rows(
                        &["Data", "MesAno", "Valor"],
                        &[
                            &[json!("2026-01-01"), json!("Jan/2026"), json!(100)],
                            &[json!("2026-02-01"), json!("Fev/2026"), json!(200)],
                        ],
                    ),
                    column_types: vec![],
                    sort_by_columns: Default::default(), is_calculated: false, expression: None, calculated_columns: ::std::collections::HashMap::new(),
                },
            ],
            // Dois relacionamentos ATIVOS no mesmo par (dCalendario<->fAberturas),
            // por colunas diferentes — exatamente o estado relatado pelo Luis.
            relationships: vec![
                DaxRelationshipInput {
                    from_table: "dCalendario".into(), from_column: "Data".into(),
                    to_table: "fAberturas".into(), to_column: "Data".into(),
                    cross_filter_direction: "single".into(), is_active: true, cardinality: "1:N".into(), },
                DaxRelationshipInput {
                    from_table: "dCalendario".into(), from_column: "MesAno".into(),
                    to_table: "fAberturas".into(), to_column: "MesAno".into(),
                    cross_filter_direction: "single".into(), is_active: true, cardinality: "1:N".into(), },
            ],
            measures: vec![],
        });

        let ctx = build_filter_context(&[], &model);
        let v = model.evaluate_dax("SUM(fAberturas[Valor])", &ctx).unwrap();
        // Sem filtro nenhum, a soma tem de ser o total real (300), nunca
        // BLANK/0 por conta da interseção dos dois relacionamentos ativos.
        assert_eq!(v, DaxValue::Integer(300));

        // Com filtro de mês em dCalendario, só o 1º relacionamento (Data)
        // propaga (o 2º foi deduplicado) — resultado determinístico e
        // igual ao que o 1º relacionamento sozinho produziria.
        let ctx_filtered = build_filter_context(
            &[NativeFilterInput { table_id: "dCalendario".into(), column: "Data".into(), values: vec![json!("2026-01-01")], ..Default::default() }],
            &model,
        );
        let v_filtered = model.evaluate_dax("SUM(fAberturas[Valor])", &ctx_filtered).unwrap();
        assert_eq!(v_filtered, DaxValue::Integer(100));
    }

    /// v0.12.1: reproduz os dados reais do Luis (dCalendario com
    /// Mês/Ano repetido — 2 datas por mês —, fAberturas com Data e
    /// Mês/Ano únicos por mês) para os três cenários relatados ao
    /// editar cardinalidade/direção pelo modal de relacionamento.
    fn rhino_model(relationships: Vec<DaxRelationshipInput>) -> DaxModel {
        let months = [
            ("Abr", "04", 124_941.54_f64),
            ("Mai", "05", 118_459.22),
            ("Jun", "06", 190_707.83),
            ("Jul", "07", 180_049.76),
            ("Ago", "08", 62_699.87),
            ("Set", "09", 114_336.68),
            ("Out", "10", 149_610.66),
            ("Nov", "11", 184_830.0),
        ];

        let mut calendar_rows: Vec<serde_json::Map<String, JsonValue>> = Vec::new();
        for (name, mm, _) in months.iter() {
            for day in ["01", "15"] {
                let mut row = serde_json::Map::new();
                row.insert("Data".into(), json!(format!("2026-{mm}-{day}")));
                row.insert("MesAno".into(), json!(format!("{name}/2026")));
                calendar_rows.push(row);
            }
        }

        let mut aberturas_rows: Vec<serde_json::Map<String, JsonValue>> = Vec::new();
        for (name, mm, valor) in months.iter() {
            let mut row = serde_json::Map::new();
            row.insert("Data".into(), json!(format!("2026-{mm}-01")));
            row.insert("MesAno".into(), json!(format!("{name}/2026")));
            row.insert("Valor".into(), json!(valor));
            aberturas_rows.push(row);
        }

        let mut m = DaxModel::new();
        m.sync_from_payload(DaxModelSyncPayload { functions: vec![],
            tables: vec![
                DaxTableInput {
                    calculation_group: None, column_format_strings: Default::default(), duckdb_table: None,
                    name: "dCalendario".into(),
                    columns: vec!["Data".into(), "MesAno".into()],
                    rows: calendar_rows,
                    column_types: vec![], sort_by_columns: Default::default(), is_calculated: false,
                    expression: None, calculated_columns: ::std::collections::HashMap::new(),
                },
                DaxTableInput {
                    calculation_group: None, column_format_strings: Default::default(), duckdb_table: None,
                    name: "fAberturas".into(),
                    columns: vec!["Data".into(), "MesAno".into(), "Valor".into()],
                    rows: aberturas_rows,
                    column_types: vec![], sort_by_columns: Default::default(), is_calculated: false,
                    expression: None, calculated_columns: ::std::collections::HashMap::new(),
                },
            ],
            relationships,
            measures: vec![],
        });
        m
    }

    fn assert_close(v: DaxValue, expected: f64) {
        match v {
            DaxValue::Decimal(x) => assert!((x - expected).abs() < 0.01, "esperado {expected}, obtido {x}"),
            DaxValue::Integer(x) => assert!(((x as f64) - expected).abs() < 0.01, "esperado {expected}, obtido {x}"),
            DaxValue::Currency(c) => assert!(((c as f64) / 10_000.0 - expected).abs() < 0.01, "esperado {expected}, obtido {c}"),
            other => panic!("esperado número ~{expected}, obtido {other:?}"),
        }
    }

    /// (1) dCalendario[Mês/Ano] -> fAberturas[Mês/Ano], N:1, direção Ambas:
    /// filtrar dCalendario[Mês/Ano]='Nov/2026' dá SUM(fAberturas[Valor]) = 184830
    /// (o "para" é o lado 1 de verdade — fAberturas[Mês/Ano] é único — e a
    /// direção "both" é o que deixa o filtro ir de dCalendario até fAberturas).
    #[test]
    fn rhino_calendario_mesano_n1_both_filters_aberturas() {
        let model = rhino_model(vec![DaxRelationshipInput {
            from_table: "dCalendario".into(), from_column: "MesAno".into(),
            to_table: "fAberturas".into(), to_column: "MesAno".into(),
            cross_filter_direction: "both".into(), is_active: true, cardinality: "N:1".into(),
        }]);
        let ctx = build_filter_context(
            &[NativeFilterInput { table_id: "dCalendario".into(), column: "MesAno".into(), values: vec![json!("Nov/2026")], ..Default::default() }],
            &model,
        );
        let v = model.evaluate_dax("SUM(fAberturas[Valor])", &ctx).unwrap();
        assert_close(v, 184_830.0);
    }

    /// (2) Bug novo do Luis: fAberturas[Mês/Ano] -> dCalendario[Mês/Ano],
    /// N:1, direção Única. dCalendario[Mês/Ano] NÃO é único (2 datas por
    /// mês), mas a cardinalidade N:1 declara `to_table` (dCalendario) como
    /// o lado "1" mesmo assim — o motor tem de HONRAR essa declaração (não
    /// inverter em silêncio), então o filtro em dCalendario[Mês/Ano] ainda
    /// propaga (dimensão -> fato é incondicional) e dá 184830, não o total
    /// cheio (1.125.635,56) que o bug produzia antes.
    #[test]
    fn rhino_aberturas_to_calendario_n1_single_still_filters_via_declared_side() {
        let model = rhino_model(vec![DaxRelationshipInput {
            from_table: "fAberturas".into(), from_column: "MesAno".into(),
            to_table: "dCalendario".into(), to_column: "MesAno".into(),
            cross_filter_direction: "single".into(), is_active: true, cardinality: "N:1".into(),
        }]);
        let ctx = build_filter_context(
            &[NativeFilterInput { table_id: "dCalendario".into(), column: "MesAno".into(), values: vec![json!("Nov/2026")], ..Default::default() }],
            &model,
        );
        let v = model.evaluate_dax("SUM(fAberturas[Valor])", &ctx).unwrap();
        assert_close(v, 184_830.0);
    }

    /// (3) Relacionamento 1:1 fAberturas[Data] <-> dCalendario[Data]: o
    /// Power BI propaga filtro SEMPRE nos dois sentidos para 1:1, mesmo
    /// com direção "Única" declarada. Confere os dois sentidos.
    #[test]
    fn rhino_one_to_one_data_filters_both_directions() {
        let model = rhino_model(vec![DaxRelationshipInput {
            from_table: "fAberturas".into(), from_column: "Data".into(),
            to_table: "dCalendario".into(), to_column: "Data".into(),
            cross_filter_direction: "single".into(), is_active: true, cardinality: "1:1".into(),
        }]);

        // dCalendario -> fAberturas (via Mês/Ano no calendário, Data é a chave 1:1).
        let ctx = build_filter_context(
            &[NativeFilterInput { table_id: "dCalendario".into(), column: "MesAno".into(), values: vec![json!("Nov/2026")], ..Default::default() }],
            &model,
        );
        let v = model.evaluate_dax("SUM(fAberturas[Valor])", &ctx).unwrap();
        assert_close(v, 184_830.0);

        // fAberturas -> dCalendario (sentido contrário, só existe para 1:1
        // porque a direção declarada é "single"): filtrando fAberturas por
        // Nov/2026, só a linha 2026-11-01 do calendário deve sobrar.
        let ctx_rev = build_filter_context(
            &[NativeFilterInput { table_id: "fAberturas".into(), column: "MesAno".into(), values: vec![json!("Nov/2026")], ..Default::default() }],
            &model,
        );
        let rows = model.get_visible_row_indices("dCalendario", &ctx_rev);
        assert_eq!(rows.len(), 1, "esperava só a linha 2026-11-01 do calendário, obteve {} linhas", rows.len());
    }

    #[test]
    fn many_to_many_does_not_invent_blank_member_for_unmatched_keys(){
        let mut model=DaxModel::new();
        let table=|name:&str,data:&[&[JsonValue]]|DaxTableInput{name:name.into(),columns:vec!["Key".into(),"Value".into()],rows:rows(&["Key","Value"],data),..Default::default()};
        model.sync_from_payload(DaxModelSyncPayload{functions:vec![],measures:vec![],tables:vec![
            table("Targets",&[&[json!(1),json!(10)],&[json!(1),json!(20)],&[json!(3),json!(999)]]),
            table("Stores",&[&[json!(1),json!(11)],&[json!(1),json!(12)],&[json!(2),json!(22)]])
        ],relationships:vec![DaxRelationshipInput{from_table:"Targets".into(),from_column:"Key".into(),to_table:"Stores".into(),to_column:"Key".into(),cross_filter_direction:"single".into(),is_active:true,cardinality:"N:N".into()}]});
        assert!(!model.has_orphan_member("Stores"));
        let ctx=build_filter_context(&[],&model);
        assert_eq!(model.evaluate_dax("SUM(Targets[Value])",&ctx).unwrap().as_f64(),Some(1029.0));
        let ctx=build_filter_context(&[NativeFilterInput{table_id:"Stores".into(),column:"Key".into(),values:vec![json!(1),json!(null)],..Default::default()}],&model);
        assert_eq!(model.evaluate_dax("SUM(Targets[Value])",&ctx).unwrap().as_f64(),Some(30.0));
    }

    #[test]
    fn target_rooted_relationships_do_not_bounce_sparse_returns_into_orders(){
        let mut model=DaxModel::new();
        let table=|name:&str,cols:&[&str],data:&[&[JsonValue]]|DaxTableInput{name:name.into(),columns:cols.iter().map(|x|x.to_string()).collect(),rows:rows(cols,data),..Default::default()};
        let rel=|from:&str,fc:&str,to:&str,tc:&str,card:&str,dir:&str|DaxRelationshipInput{from_table:from.into(),from_column:fc.into(),to_table:to.into(),to_column:tc.into(),cross_filter_direction:dir.into(),is_active:true,cardinality:card.into()};
        model.sync_from_payload(DaxModelSyncPayload{functions:vec![],measures:vec![],tables:vec![
          table("Stores",&["ID"],&[&[json!(1)],&[json!(2)]]),
          table("Orders",&["ID","Store","Amount"],&[&[json!(10),json!(1),json!(100)],&[json!(11),json!(1),json!(200)],&[json!(12),json!(2),json!(900)]]),
          table("Returns",&["ID"],&[&[json!(10)]]),
        ],relationships:vec![rel("Orders","Store","Stores","ID","N:1","single"),rel("Returns","ID","Orders","ID","1:1","both")]});
        let c=build_filter_context(&[NativeFilterInput{table_id:"Stores".into(),column:"ID".into(),values:vec![json!(1)],..Default::default()}],&model);
        assert_eq!(model.evaluate_dax("SUM(Orders[Amount])",&c).unwrap().as_f64(),Some(300.0));
        assert_eq!(model.get_visible_row_indices("Returns",&c).len(),1);
    }
