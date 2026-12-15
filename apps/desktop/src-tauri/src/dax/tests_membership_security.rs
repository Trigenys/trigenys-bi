use crate::dax::{build_filter_context,DaxModel,DaxModelSyncPayload,DaxTableInput,DaxRelationshipInput,DaxRoleInput,DaxRoleTablePermission,DaxValue};
use serde_json::json;

fn fixture() -> DaxModel {
    let table = |name:&str, columns:Vec<&str>, rows:Vec<serde_json::Value>| DaxTableInput {
        name:name.into(), columns:columns.into_iter().map(str::to_owned).collect(),
        rows:rows.into_iter().map(|r|r.as_object().unwrap().clone()).collect(), ..Default::default()
    };
    let mut model=DaxModel::new();
    model.sync_from_payload(DaxModelSyncPayload {
        tables:vec![
            table("Region",vec!["ID","Name"],vec![json!({"ID":1,"Name":"Allowed"}),json!({"ID":2,"Name":"Hidden"})]),
            table("Sales",vec!["RegionID","Amount"],vec![json!({"RegionID":1,"Amount":10}),json!({"RegionID":2,"Amount":999})])
        ],
        relationships:vec![DaxRelationshipInput{from_table:"Sales".into(),from_column:"RegionID".into(),to_table:"Region".into(),to_column:"ID".into(),cross_filter_direction:"single".into(),is_active:true,cardinality:"N:1".into()}],
        measures:vec![],functions:vec![]
    });
    model.roles=vec![DaxRoleInput{name:"Allowed".into(),model_permission:"read".into(),table_permissions:vec![DaxRoleTablePermission{table:"Region".into(),filter_expression:"Region[ID] = 1".into()}]}];
    model
}
#[test]
fn all_table_and_column_iterators_never_enumerate_hidden_rows() {
    let mut model=fixture();
    let cases=[("COUNTROWS(ALL(Region))",2),("COUNTROWS(ALL(Region[ID]))",2),("COUNTROWS(ALL(Region[ID], Region[Name]))",2),("COUNTROWS(ALLSELECTED(Region))",2),("COUNTROWS(ALL(Sales))",2),("COUNTROWS(ALL(Sales[Amount]))",2)];
    for (expr,n) in cases { assert_eq!(model.evaluate_dax(expr,&build_filter_context(&[],&model)).unwrap().as_f64(),Some(n as f64),"{expr}"); }
    model.active_roles=vec!["Allowed".into()];
    for (expr,_) in cases { assert_eq!(model.evaluate_dax(expr,&build_filter_context(&[],&model)).unwrap().as_f64(),Some(1.0),"{expr}"); }
    assert_eq!(model.evaluate_dax("SUMX(ALL(Sales), Sales[Amount])",&build_filter_context(&[],&model)).unwrap().as_f64(),Some(10.0));
}
#[test]
fn in_accepts_table_expression_and_rejects_mismatched_arity() {
    let mut model=fixture();
    let ctx=build_filter_context(&[],&model);
    assert_eq!(model.evaluate_dax("2 IN VALUES(Region[ID])",&ctx).unwrap(),DaxValue::Boolean(true));
    assert_eq!(model.evaluate_dax("3 IN VALUES(Region[ID])",&ctx).unwrap(),DaxValue::Boolean(false));
    assert_eq!(model.evaluate_dax("2 IN {1,2}",&ctx).unwrap(),DaxValue::Boolean(true));
    assert!(model.evaluate_dax("2 IN Region",&ctx).is_err());
    model.active_roles=vec!["Allowed".into()];
    assert_eq!(model.evaluate_dax("2 IN ALL(Region[ID])",&build_filter_context(&[],&model)).unwrap(),DaxValue::Boolean(false));
}

#[test]
fn relationship_override_cannot_remove_precomputed_role_restrictions(){
    let mut m=fixture();
    m.active_roles=vec!["Allowed".into()];
    let ctx=build_filter_context(&[],&m);
    assert_eq!(m.evaluate_dax("CALCULATE(SUM(Sales[Amount]), CROSSFILTER(Sales[RegionID], Region[ID], NONE))",&ctx).unwrap().as_f64(),Some(10.0));
    assert_eq!(m.evaluate_dax("CALCULATE(COUNTROWS(ALL(Sales)), CROSSFILTER(Sales[RegionID], Region[ID], NONE))",&ctx).unwrap().as_f64(),Some(1.0));
    m.active_roles.clear();
    let ctx=build_filter_context(&[],&m);
    assert_eq!(m.evaluate_dax("CALCULATE(SUM(Sales[Amount]), CROSSFILTER(Sales[RegionID], Region[ID], NONE))",&ctx).unwrap().as_f64(),Some(1009.0));
}

#[test]
fn explicit_security_direction_is_independent_of_visual_direction(){
    let mut m=fixture();
    m.roles=vec![DaxRoleInput{name:"Allowed".into(),model_permission:"read".into(),table_permissions:vec![DaxRoleTablePermission{table:"Sales".into(),filter_expression:"Sales[Amount] = 10".into()}]}];
    m.active_roles=vec!["Allowed".into()];
    let policy=|direction:&str|crate::dax::RelationshipSecurityInput{from_table:"Sales".into(),from_column:"RegionID".into(),to_table:"Region".into(),to_column:"ID".into(),direction:direction.into()};
    m.set_relationship_security(vec![policy("single")]);
    assert_eq!(m.evaluate_dax("COUNTROWS(Region)",&build_filter_context(&[],&m)).unwrap().as_f64(),Some(2.0));
    m.set_relationship_security(vec![policy("both")]);
    assert_eq!(m.evaluate_dax("COUNTROWS(Region)",&build_filter_context(&[],&m)).unwrap().as_f64(),Some(1.0));
    m.set_relationship_security(vec![policy("none")]);
    assert_eq!(m.evaluate_dax("COUNTROWS(Region)",&build_filter_context(&[],&m)).unwrap().as_f64(),Some(2.0));
}

#[test]
fn separate_role_propagation_is_additive_and_unknown_role_denies(){
    let mut m=fixture();
    m.roles.push(DaxRoleInput{name:"Other".into(),model_permission:"read".into(),table_permissions:vec![DaxRoleTablePermission{table:"Sales".into(),filter_expression:"Sales[Amount] = 999".into()}]});
    m.active_roles=vec!["Allowed".into(),"Other".into()];
    let ctx=build_filter_context(&[],&m);
    assert_eq!(m.get_visible_row_indices("Sales",&ctx).len(),2);
    assert_eq!(m.get_visible_row_indices("Region",&ctx).len(),2);
    m.active_roles=vec!["not-defined".into()];
    let ctx=build_filter_context(&[],&m);
    assert!(m.get_visible_row_indices("Sales",&ctx).is_empty());
    assert!(m.get_visible_row_indices("Region",&ctx).is_empty());
}
#[test]
fn conflicting_relationship_security_metadata_denies_role_view(){
    let mut m=fixture();
    let policy=|direction:&str|crate::dax::RelationshipSecurityInput{from_table:"Sales".into(),from_column:"RegionID".into(),to_table:"Region".into(),to_column:"ID".into(),direction:direction.into()};
    m.set_relationship_security(vec![policy("single"),policy("none")]);
    m.active_roles=vec!["Allowed".into()];
    let ctx=build_filter_context(&[],&m);
    assert!(m.get_visible_row_indices("Sales",&ctx).is_empty());
    assert!(m.get_visible_row_indices("Region",&ctx).is_empty());
}
