use super::*;
use serde_json::json;

fn fixture()->DaxModel{
    let table=|name:&str,rows:Vec<serde_json::Value>|DaxTableInput{
        name:name.into(),columns:vec!["ID".into()],rows:rows.into_iter().map(|r|r.as_object().unwrap().clone()).collect(),..Default::default()
    };
    let mut model=DaxModel::new();
    model.sync_from_payload(DaxModelSyncPayload{tables:vec![table("Products",vec![json!({"ID":1}),json!({"ID":2}),json!({"ID":3})]),table("Orders",vec![json!({"ID":1}),json!({"ID":3})])],relationships:vec![],measures:vec![],functions:vec![]});
    model
}
#[test]
fn table_vars_materialize_once_and_are_case_insensitive(){
    let m=fixture();let c=build_filter_context(&[],&m);
    assert_eq!(m.evaluate_dax("VAR A = VALUES(Products[ID]) VAR B = VALUES(Orders[ID]) VAR Missing = EXCEPT(A,B) RETURN COUNTROWS(missing)",&c).unwrap().as_f64(),Some(1.0));
    assert_eq!(m.evaluate_dax("VAR Missing = EXCEPT(VALUES(Products[ID]),VALUES(Orders[ID])) RETURN 2 IN Missing",&c).unwrap(),DaxValue::Boolean(true));
    assert_eq!(m.evaluate_dax("VAR x = 7 RETURN x + 1",&c).unwrap().as_f64(),Some(8.0));
    assert!(m.evaluate_dax("VAR x = VALUES(Products[ID]) RETURN x + 1",&c).is_err());
    assert!(m.evaluate_dax("VAR x = 7 RETURN COUNTROWS(x)",&c).is_err());
}
#[test]
fn table_vars_survive_calculate_context_changes_without_re_evaluation(){
    let m=fixture();let c=build_filter_context(&[NativeFilterInput{table_id:"Products".into(),column:"ID".into(),values:vec![json!(2)],..Default::default()}],&m);
    assert_eq!(m.evaluate_dax("VAR Snapshot = VALUES(Products[ID]) RETURN CALCULATE(COUNTROWS(Snapshot), ALL(Products))",&c).unwrap().as_f64(),Some(1.0));
    assert_eq!(m.evaluate_dax("VAR Snapshot = VALUES(Products[ID]) RETURN CALCULATE(COUNTROWS(Products), ALL(Products))",&c).unwrap().as_f64(),Some(3.0));
}
#[test]
fn table_return_var_block_supports_calculated_table(){
    let m=fixture();let c=build_filter_context(&[],&m);
    let ast=parser::parse_dax("VAR Sold = SELECTCOLUMNS(Orders, \"ID\", Orders[ID]) VAR AllIDs = SELECTCOLUMNS(ALL(Products), \"ID\", Products[ID]) VAR Missing = EXCEPT(AllIDs,Sold) RETURN SELECTCOLUMNS(FILTER(ALL(Products), Products[ID] IN Missing), \"ID\", Products[ID])").unwrap();
    let result=evaluator::evaluate_table_ast("NeverSold",&ast,&m,&c).unwrap();
    assert_eq!(result.rows.len(),1);
    assert_eq!(result.rows[0][0].as_f64(),Some(2.0));
}

#[test]
fn calculate_direct_table_variables_and_treatas_validation() {
    let m = fixture();
    let c = build_filter_context(&[], &m);
    assert_eq!(m.evaluate_dax("VAR A = FILTER(ALL(Products[ID]), Products[ID] = 2) RETURN CALCULATE(COUNTROWS(Products), A)", &c).unwrap().as_f64(), Some(1.0));
    assert_eq!(m.evaluate_dax("VAR A = {2,3} RETURN CALCULATE(COUNTROWS(Products), Products[ID] IN A)", &c).unwrap().as_f64(), Some(2.0));
    for expr in [
        "CALCULATE(COUNTROWS(Products), TREATAS({1}, Products[ID], Orders[ID]))",
        "CALCULATE(COUNTROWS(Products), TREATAS({(1,2)}, Products[ID]))",
        "CALCULATE(COUNTROWS(Products), TREATAS({1}, Products[Missing]))",
        "CALCULATE(COUNTROWS(Products), TREATAS({(1,2)}, Products[ID], Products[ID]))",
    ] { assert!(m.evaluate_dax(expr, &c).is_err(), "{expr}"); }
}

#[test]
fn calculate_membership_preserves_tuple_correlation_and_keepfilters() {
    let mut m = DaxModel::new();
    m.sync_from_payload(DaxModelSyncPayload {
        tables: vec![DaxTableInput {
            name: "Pairs".into(), columns: vec!["A".into(),"B".into()],
            rows: vec![json!({"A":1,"B":"x"}),json!({"A":1,"B":"y"}),json!({"A":2,"B":"x"}),json!({"A":2,"B":"y"})]
                .into_iter().map(|r| r.as_object().unwrap().clone()).collect(), ..Default::default()
        }], relationships:vec![], measures:vec![], functions:vec![],
    });
    let c = build_filter_context(&[], &m);
    let expr = "CALCULATE(COUNTROWS(Pairs), (Pairs[A],Pairs[B]) IN {(1,\"x\"),(2,\"y\")})";
    assert_eq!(m.evaluate_dax(expr, &c).unwrap().as_f64(), Some(2.0));
    let restricted = build_filter_context(&[NativeFilterInput{table_id:"Pairs".into(),column:"A".into(),values:vec![json!(1)],..Default::default()}],&m);
    assert_eq!(m.evaluate_dax(expr, &restricted).unwrap().as_f64(), Some(2.0));
    assert_eq!(m.evaluate_dax("CALCULATE(COUNTROWS(Pairs), KEEPFILTERS((Pairs[A],Pairs[B]) IN {(1,\"x\"),(2,\"y\")}))",&restricted).unwrap().as_f64(),Some(1.0));
    assert_eq!(m.evaluate_dax("CALCULATE(COUNTROWS(Pairs), (Pairs[A],Pairs[B]) IN {(1,\"x\"),(2,\"y\")}, (Pairs[B],Pairs[A]) IN {(\"x\",1),(\"x\",2)})",&c).unwrap().as_f64(),Some(1.0));
    assert!(m.evaluate_dax("CALCULATE(COUNTROWS(Pairs), (Pairs[A],Pairs[B]) IN {1})",&c).is_err());
}

#[test]
fn generate_and_generateall_correlated_rows() {
    let m=fixture();let c=build_filter_context(&[],&m);
    let inner="GENERATE(Products, FILTER(Orders, Orders[ID] = Products[ID]))";
    let outer="GENERATEALL(Products, FILTER(Orders, Orders[ID] = Products[ID]))";
    for (expr,want) in [(inner,2.0),(outer,3.0)] {
        let src=format!("VAR T = {expr} RETURN COUNTROWS(T)");
        assert_eq!(m.evaluate_dax(&src,&c).unwrap().as_f64(),Some(want),"{src}");
    }
    assert_eq!(m.evaluate_dax(&format!("SUMX({outer}, Orders[ID])"),&c).unwrap().as_f64(),Some(4.0));
    assert!(m.evaluate_dax("COUNTROWS(GENERATE({1},{2}))",&c).is_err());
}
#[test]
fn natural_joins_preserve_duplicates_and_unmatched_rows() {
    let m=fixture();let c=build_filter_context(&[],&m);
    let l="DATATABLE(\"K\", INTEGER, \"L\", STRING, {{1,\"a\"},{2,\"b\"}})";
    let r="DATATABLE(\"K\", INTEGER, \"R\", INTEGER, {{1,10},{1,20}})";
    for (f,want) in [("NATURALINNERJOIN",2.0),("NATURALLEFTOUTERJOIN",3.0)] {
        let src=format!("VAR T = {f}({l},{r}) RETURN COUNTROWS(T)");
        assert_eq!(m.evaluate_dax(&src,&c).unwrap().as_f64(),Some(want),"{src}");
        assert_eq!(m.evaluate_dax(&format!("SUMX({f}({l},{r}),[R])"),&c).unwrap().as_f64(),Some(30.0));
    }
    assert!(m.evaluate_dax("COUNTROWS(NATURALINNERJOIN(Products, Orders))",&c).is_err());
    assert!(m.evaluate_dax("COUNTROWS(NATURALINNERJOIN({1},{\"1\"}))",&c).is_err());
    assert!(m.evaluate_dax("COUNTROWS(NATURALINNERJOIN({1}, DATATABLE(\"Other\",INTEGER,{{1}})))",&c).is_err());
    assert_eq!(m.evaluate_dax("COUNTROWS(NATURALINNERJOIN({0.12345671},{0.12345672}))",&c).unwrap().as_f64(),Some(0.0));
}

#[test]
fn groupby_currentgroup_aggregates_visible_rows(){
    let m=fixture();let c=build_filter_context(&[],&m);
    let src="DATATABLE(\"K\",INTEGER,\"V\",INTEGER,{{1,10},{1,20},{2,30}})";
    let grouped=format!("GROUPBY({src},[K],\"Total\",SUMX(CURRENTGROUP(),[V]),\"N\",COUNTX(CURRENTGROUP(),[V]))");
    assert_eq!(m.evaluate_dax(&format!("COUNTROWS({grouped})"),&c).unwrap().as_f64(),Some(2.0));
    assert_eq!(m.evaluate_dax(&format!("SUMX({grouped},[Total])"),&c).unwrap().as_f64(),Some(60.0));
    assert_eq!(m.evaluate_dax(&format!("SUMX({grouped},[N])"),&c).unwrap().as_f64(),Some(3.0));
    assert!(m.evaluate_dax("COUNTROWS(CURRENTGROUP())",&c).is_err());
    assert!(m.evaluate_dax("COUNTROWS(GROUPBY(Products,Products[ID],\"N\",COUNTROWS(Products)))",&c).is_err());
    let filtered=build_filter_context(&[NativeFilterInput{table_id:"Products".into(),column:"ID".into(),values:vec![json!(2)],..Default::default()}],&m);
    assert_eq!(m.evaluate_dax("SUMX(GROUPBY(Products,Products[ID],\"N\",SUMX(CURRENTGROUP(),Products[ID])),[N])",&filtered).unwrap().as_f64(),Some(2.0));
}

#[test]
fn variadic_set_operations_and_cartesian_products(){
    let m=fixture();let c=build_filter_context(&[],&m);
    assert_eq!(m.evaluate_dax("COUNTROWS(UNION({1},{2},{2},{3}))",&c).unwrap().as_f64(),Some(4.0));
    assert_eq!(m.evaluate_dax("COUNTROWS(INTERSECT({0.12345671},{0.12345672}))",&c).unwrap().as_f64(),Some(0.0));
    assert_eq!(m.evaluate_dax("COUNTROWS(EXCEPT({1,1,2},{2}))",&c).unwrap().as_f64(),Some(2.0));
    assert!(m.evaluate_dax("COUNTROWS(INTERSECT({1},{1},{1}))",&c).is_err());
    let cart="CROSSJOIN(Products,Orders,DATATABLE(\"Extra\",INTEGER,{{4},{5}}))";
    assert_eq!(m.evaluate_dax(&format!("COUNTROWS({cart})"),&c).unwrap().as_f64(),Some(12.0));
    assert!(m.evaluate_dax("COUNTROWS(CROSSJOIN({1},{2}))",&c).is_err());
    assert!(m.evaluate_dax("COUNTROWS(CROSSJOIN(SELECTCOLUMNS(GENERATESERIES(1,1001),\"A\",[Value]),SELECTCOLUMNS(GENERATESERIES(1,1001),\"B\",[Value])))",&c).is_err());
}

#[test]
fn union_and_groupby_materialize_typed_columns(){
    let m=fixture();let c=build_filter_context(&[],&m);
    let run=|src:&str| evaluator::evaluate_table_ast("Result",&parser::parse_dax(src).unwrap(),&m,&c).unwrap();
    let result=run("UNION(DATATABLE(\"X\", INTEGER, {{1}}), DATATABLE(\"Other\", DOUBLE, {{2.5}}), DATATABLE(\"X\", INTEGER, {{3}}))");
    assert_eq!(result.col_types,vec![ColumnType::Decimal]);
    assert_eq!(result.rows,vec![vec![DaxValue::Decimal(1.0)],vec![DaxValue::Decimal(2.5)],vec![DaxValue::Decimal(3.0)]]);
    let text=run("UNION({1},{\"a\"},{BLANK()})");
    assert_eq!(text.rows,vec![vec![DaxValue::Text("1".into())],vec![DaxValue::Text("a".into())],vec![DaxValue::Blank]]);
    let grouped=run("GROUPBY(DATATABLE(\"K\",INTEGER,\"V\",INTEGER,{{1,10},{1,20}}),[K],\"N\",COUNTX(CURRENTGROUP(),[V]))");
    assert_eq!(grouped.col_types,vec![ColumnType::Integer,ColumnType::Integer]);
}
