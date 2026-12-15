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
