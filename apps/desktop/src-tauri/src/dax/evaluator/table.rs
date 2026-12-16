//! Table expressions (physical, synthetic and row-filtering) and synthetic-table column lineage.

use super::*;

pub(super) fn extract_table_name(expr: Option<&Expr>) -> Result<String, String> {
    match expr {
        Some(Expr::Ident(t)) => Ok(t.clone()),
        _ => Err("Esperado nome de tabela".to_string()),
    }
}

pub(super) enum TableEval<'a> {
    Borrowed(&'a DaxTableData),
    Owned(DaxTableData),
    Shared(std::sync::Arc<DaxTableData>),
}

impl<'a> TableEval<'a> {
    pub(super) fn as_ref(&self) -> &DaxTableData {
        match self {
            TableEval::Borrowed(t) => t,
            TableEval::Owned(t) => t,
            TableEval::Shared(t) => t.as_ref(),
        }
    }
}

// Removing visual filters must never enumerate rows excluded by the current role.
fn security_visible_indices(model: &DaxModel, table: &DaxTableData, ctx: &FilterContext) -> Vec<usize> {
    if ctx.rls_row_masks.is_empty() { return (0..table.rows.len()).collect(); }
    let security = FilterContext { rls_row_masks: ctx.rls_row_masks.clone(), ..Default::default() };
    model.get_visible_row_indices(&table.name, &security)
}

pub(super) fn eval_table_expr<'a>(
    expr: &Expr,
    model: &'a DaxModel,
    ctx: &FilterContext,
    row_stack: &[RowContext<'_>],
    vars: &VarScope,
) -> Result<(TableEval<'a>, Vec<usize>, FilterContext), String> {
    if let Expr::VarBlock{bindings,body}=expr {
        let local=bind_vars(bindings,model,ctx,row_stack,vars)?;
        return eval_table_expr(body,model,ctx,row_stack,&local);
    }
    if let Expr::Ident(id)=expr {
        if let Some(value)=vars.get(&id.to_lowercase()){
            return match value {
                VarValue::Table(snapshot)=>Ok((TableEval::Shared(snapshot.clone()),(0..snapshot.rows.len()).collect(),ctx.clone())),
                VarValue::Scalar(_)=>Err(format!("Scalar variable '{}' used as table",id)),
            };
        }
    }
    if let Expr::Call { name, args } = expr {
        let upper = name.to_uppercase();
        if upper=="__TABLE_CONSTRUCTOR"{
            let table=eval_constructor(args,model,ctx,row_stack,vars)?;
            let n=table.rows.len();
            return Ok((TableEval::Owned(table),(0..n).collect(),ctx.clone()));
        }
        if upper=="CURRENTGROUP"{
            if !args.is_empty(){return Err("CURRENTGROUP takes no arguments".into());}
            return match vars.get("<currentgroup>"){
                Some(VarValue::Table(t))=>Ok((TableEval::Shared(t.clone()),(0..t.rows.len()).collect(),ctx.clone())),
                _=>Err("CURRENTGROUP is only allowed in GROUPBY extension aggregates".into()),
            };
        }
        if upper=="GROUPBY"{return eval_groupby(args,model,ctx,row_stack,vars);}
        if upper=="DATATABLE"{
            let mut table=eval_datatable(args)?;
            table.name=virtual_name(model,&table.name);
            let n=table.rows.len();
            return Ok((TableEval::Owned(table),(0..n).collect(),ctx.clone()));
        }
        if matches!(upper.as_str(), "VALUES" | "DISTINCT" | "ALL" | "ALLSELECTED") {
            if args.len() >= 2 && args.iter().all(|a| matches!(a, Expr::TableColRef { .. })) {
                return eval_multicol_table_fn(&upper, args, model, ctx);
            }
            if let Some(Expr::TableColRef { table, column }) = args.first() {
                // VALUES/DISTINCT/ALL over a *single* column conceptually returns a
                // one-column table. Materialize it as such (instead of returning the
                // underlying physical table + representative row indices) so that any
                // later context transition over its rows only narrows that one column,
                // letting relationships propagate the rest instead of pinning every
                // other column of an arbitrary representative row.
                let tbl = model
                    .get_table(table)
                    .ok_or_else(|| format!("Tabela '{}' não encontrada", table))?;
                let cidx = tbl
                    .get_col_idx(column)
                    .ok_or_else(|| format!("Coluna '{}[{}]' não encontrada", table, column))?;
                let (source_indices, base_ctx): (Vec<usize>, FilterContext) =
                    if upper == "VALUES" || upper == "DISTINCT" {
                        (model.get_visible_row_indices(table, ctx), ctx.clone())
                    } else if upper == "ALLSELECTED" {
                        // §3 item 3: restore the visual's shadow filter on this
                        // column, not the model-wide unfiltered state.
                        let shadow = ctx.shadow_ctx();
                        let mut restored = ctx.clone();
                        match shadow.filters.get(&tbl.name.to_lowercase()).and_then(|m| m.get(&column.to_lowercase())) {
                            Some(v) => restored.set_column_filter(&tbl.name, column, v.clone()),
                            None => restored.clear_column(&tbl.name, column),
                        }
                        (model.get_visible_row_indices(table, &restored), restored)
                    } else {
                        let mut cleared = ctx.clone();
                        cleared.clear_column(&tbl.name, column);
                        (security_visible_indices(model, tbl, ctx), cleared)
                    };
                let mut seen = HashSet::new();
                let mut values = Vec::new();
                for r_idx in source_indices {
                    let v = tbl.rows[r_idx][cidx].clone();
                    if seen.insert(v.canonical_key()) {
                        values.push(v);
                    }
                }
                // Blank member: VALUES (never ALL/DISTINCT/ALLSELECTED) over a
                // column of a dimension with an orphan FK surfaces one extra
                // BLANK row, unless this column is itself directly filtered
                // (a direct filter can never match the blank member).
                if upper == "VALUES" {
                    let has_direct_filter = ctx
                        .filters
                        .get(&tbl.name.to_lowercase())
                        .and_then(|m| m.get(&column.to_lowercase()))
                        .is_some_and(|s| !s.is_empty());
                    if !has_direct_filter
                        && model.has_orphan_member(table)
                        && seen.insert(DaxValue::Blank.canonical_key())
                    {
                        values.push(DaxValue::Blank);
                    }
                }
                let mut col_index = HashMap::new();
                col_index.insert(column.to_lowercase(), 0);
                let rows: Vec<Vec<DaxValue>> = values.into_iter().map(|v| vec![v]).collect();
                let n = rows.len();
                let synth = DaxTableData { is_calculated: false, 
                    name: tbl.name.clone(),
                    columns: vec![column.clone()],
                    col_index,
                    col_types: vec![ColumnType::Text],
                    rows,
                    sort_by_columns: HashMap::new(),
                };
                return Ok((TableEval::Owned(synth), (0..n).collect(), base_ctx));
            }
        }
        if matches!(upper.as_str(), "UNION" | "INTERSECT" | "EXCEPT") {
            if args.len()<2 || (upper!="UNION"&&args.len()!=2){return Err(format!("{upper} invalid table arity"));}
            let (first,indices,c1)=eval_table_expr(&args[0],model,ctx,row_stack,vars)?;
            let first=first.as_ref();
            let width=first.columns.len();
            let mut rows=Vec::new();
            if upper=="UNION"{
                let mut lineage=(0..width).map(|i|column_lineage(model,first,i)).collect::<Vec<_>>();
                let mut types=first.col_types.clone();
                for &i in &indices{push_combined(&mut rows,&first.rows[i],std::iter::empty(),width)?;}
                for arg in &args[1..]{
                    let (next,ii,_)=eval_table_expr(arg,model,ctx,row_stack,vars)?;
                    let next=next.as_ref();
                    if next.columns.len()!=width{return Err("UNION requires equal table widths".into());}
                    for i in 0..width{
                        if lineage[i]!=column_lineage(model,next,i){lineage[i]=None;}
                        if types[i]!=next.col_types[i]{types[i]=ColumnType::Text;}
                    }
                    for i in ii{push_combined(&mut rows,&next.rows[i],std::iter::empty(),width)?;}
                }
                let columns=first.columns.iter().enumerate().map(|(i,c)|{
                    lineage[i].as_ref().map(|(t,c)|qualified_col_name(t,c)).unwrap_or_else(||split_qualified_col(c).map_or_else(||c.clone(),|(_,c)|c.to_owned()))
                }).collect::<Vec<_>>();
                combinator_schema(&columns)?;
                for i in 0..width { types[i]=normalize_table_column(&mut rows,i,types[i])?; }
                let n=rows.len();let mut result=synth_table(virtual_name(model,"__union"),columns,rows);result.col_types=types;
                return Ok((TableEval::Owned(result),(0..n).collect(),c1));
            }
            let (second,ii,_)=eval_table_expr(&args[1],model,ctx,row_stack,vars)?;
            let second=second.as_ref();
            if second.columns.len()!=width{return Err(format!("{upper} requires equal table widths"));}
            let key=|row:&[DaxValue]|row.iter().map(exact_join_key).collect::<Result<Vec<_>,_>>();
            if ii.len().saturating_mul(width)>COMBINATOR_MAX_CELLS{return Err(format!("{upper} index exceeds cell budget"));}
            let keys=ii.iter().map(|&i|key(&second.rows[i])).collect::<Result<HashSet<_>,_>>()?;
            for i in indices{
                if keys.contains(&key(&first.rows[i])?)==(upper=="INTERSECT"){
                    push_combined(&mut rows,&first.rows[i],std::iter::empty(),width)?;
                }
            }
            let n=rows.len();let result=DaxTableData{rows,name:first.name.clone(),columns:first.columns.clone(),col_index:first.col_index.clone(),col_types:first.col_types.clone(),sort_by_columns:first.sort_by_columns.clone(),is_calculated:false};
            return Ok((TableEval::Owned(result),(0..n).collect(),c1));
        }
        if matches!(upper.as_str(), "GENERATE" | "GENERATEALL" | "NATURALINNERJOIN" | "NATURALLEFTOUTERJOIN") {
            return eval_table_combinator(&upper, args, model, ctx, row_stack, vars);
        }
        if upper == "CROSSJOIN" {
            if args.len()<2{return Err("CROSSJOIN requires two or more tables".into());}
            let mut columns=Vec::new();let mut types=Vec::new();let mut rows=vec![Vec::new()];
            for arg in args{
                let (table,indices,_)=eval_table_expr(arg,model,ctx,row_stack,vars)?;
                let table=table.as_ref();
                columns.extend(combinator_columns(model,table));types.extend(table.col_types.iter().copied());
                combinator_schema(&columns)?;
                let count=rows.len().checked_mul(indices.len()).ok_or("CROSSJOIN row count overflow")?;
                if count>COMBINATOR_MAX_ROWS||count.saturating_mul(columns.len())>COMBINATOR_MAX_CELLS{return Err("CROSSJOIN output budget exceeded".into());}
                let mut next=Vec::with_capacity(count);
                for l in &rows{for &i in &indices{push_combined(&mut next,l,table.rows[i].iter().cloned(),columns.len())?;}}
                rows=next;
            }
            let n=rows.len();let mut result=synth_table(virtual_name(model,"__crossjoin"),columns,rows);result.col_types=types;
            return Ok((TableEval::Owned(result),(0..n).collect(),ctx.clone()));
        }
        if upper == "SUMMARIZE" && !args.is_empty() {
            return eval_summarize(args, model, ctx, row_stack, vars);
        }
        if upper == "SUMMARIZECOLUMNS" {
            return eval_summarizecolumns(args, model, ctx, row_stack, vars);
        }
        if (upper == "ADDCOLUMNS" || upper == "SELECTCOLUMNS") && !args.is_empty() {
            return eval_add_select_columns(upper == "ADDCOLUMNS", args, model, ctx, row_stack, vars);
        }
        if upper == "CALENDAR" {
            return eval_calendar(args, model, ctx, row_stack, vars);
        }
        if upper == "CALENDARAUTO" {
            return eval_calendarauto(args, model, ctx, row_stack, vars);
        }
        if upper == "OFFSET" {
            return super::window::eval_offset(args, model, ctx, row_stack, vars);
        }
        if upper == "INDEX" {
            return super::window::eval_index(args, model, ctx, row_stack, vars);
        }
        if upper == "WINDOW" {
            return super::window::eval_window(args, model, ctx, row_stack, vars);
        }
        if name.eq_ignore_ascii_case("GENERATESERIES") {
            let start = args
                .first()
                .map(|a| evaluate_scoped(a, model, ctx, row_stack, vars))
                .transpose()?
                .and_then(|v| v.as_f64())
                .unwrap_or(1.0);
            let end = args
                .get(1)
                .map(|a| evaluate_scoped(a, model, ctx, row_stack, vars))
                .transpose()?
                .and_then(|v| v.as_f64())
                .unwrap_or(start);
            let step = args
                .get(2)
                .map(|a| evaluate_scoped(a, model, ctx, row_stack, vars))
                .transpose()?
                .and_then(|v| v.as_f64())
                .unwrap_or(1.0);

            let mut rows = Vec::new();
            if step.abs() > 1e-12 {
                let mut cur = start;
                let max_iters = 100_000usize;
                for _ in 0..max_iters {
                    if (step > 0.0 && cur > end + 1e-9) || (step < 0.0 && cur < end - 1e-9) {
                        break;
                    }
                    rows.push(vec![DaxValue::number_smart(cur)]);
                    cur += step;
                }
            }
            let mut col_index = HashMap::new();
            col_index.insert("value".to_string(), 0);
            let tbl = DaxTableData { is_calculated: false, 
                name: "GENERATESERIES".to_string(),
                columns: vec!["Value".to_string()],
                col_index,
                col_types: vec![ColumnType::Decimal],
                rows,
                sort_by_columns: HashMap::new(),
            };
            let indices: Vec<usize> = (0..tbl.rows.len()).collect();
            return Ok((TableEval::Owned(tbl), indices, ctx.clone()));
        }
    }
    eval_base_table_expr(expr, model, ctx, row_stack, vars)
}

// Adapt the pinned DashCraft GENERATE and hash-indexed natural join
// contracts to native rows. Keep original values, lineage and RLS visibility.
const COMBINATOR_MAX_ROWS: usize = 1_000_000;
const COMBINATOR_MAX_CELLS: usize = 8_000_000;

/// Allocate a virtual table identity that cannot be mistaken for a physical model table.
fn virtual_name(model:&DaxModel, base:&str)->String {
    let mut name=base.to_owned();
    while model.get_table(&name).is_some(){name.push('_');}
    name
}

/// Table constructor and UNION share one promotion policy. Format exact
/// integer/currency values without routing them through floating point.
fn coercion_text(value:&DaxValue)->String{
    match value {
        DaxValue::Currency(scaled)=>{
            let n=scaled.unsigned_abs();
            let sign=if *scaled<0{"-"}else{""};
            let fraction=format!("{:04}",n%10_000);
            if n%10_000==0{format!("{sign}{}",n/10_000)}
            else{format!("{sign}{}.{}",n/10_000,fraction.trim_end_matches('0'))}
        }
        DaxValue::Decimal(n)=>n.to_string(),
        v=>v.as_display_string(),
    }
}
fn normalize_table_column(rows:&mut [Vec<DaxValue>],i:usize,fallback:ColumnType)->Result<ColumnType,String>{
        let mut kind=None;
        for row in rows.iter(){
            let next=match row[i]{
                DaxValue::Blank=>continue,DaxValue::Integer(_)=>ColumnType::Integer,DaxValue::Decimal(_)=>ColumnType::Decimal,
                DaxValue::Currency(_)=>ColumnType::Currency,DaxValue::Text(_)=>ColumnType::Text,DaxValue::Boolean(_)=>ColumnType::Boolean,
                DaxValue::DateTime(_)=>ColumnType::Date,
            };
            kind=Some(match (kind,next){
                (None,t)=>t,(Some(t),u) if t==u=>t,
                (Some(ColumnType::Integer),ColumnType::Decimal)|(Some(ColumnType::Decimal),ColumnType::Integer)=>ColumnType::Decimal,
                (Some(ColumnType::Currency),ColumnType::Integer)|(Some(ColumnType::Integer),ColumnType::Currency)=>ColumnType::Currency,
                (Some(ColumnType::Decimal),ColumnType::Currency)|(Some(ColumnType::Currency),ColumnType::Decimal)=>ColumnType::Decimal,
                _=>ColumnType::Text,
            });
        }
        let kind=kind.unwrap_or(fallback);
        for row in rows.iter_mut(){
            if row[i].is_blank(){continue;}
            row[i]=match (kind,&row[i]){
                (ColumnType::Text,v)=>DaxValue::Text(coercion_text(v)),
                (ColumnType::Decimal,v)=>DaxValue::Decimal(v.as_f64().ok_or("Invalid table number")?),
                (ColumnType::Currency,DaxValue::Integer(v))=>DaxValue::Currency(v.checked_mul(10_000).ok_or("Table currency overflow")?),
                _=>row[i].clone(),
            };
        }
        Ok(kind)
}

fn combinator_columns(model: &DaxModel, table: &DaxTableData) -> Vec<String> {
    table.columns.iter().enumerate().map(|(i, name)| {
        column_lineage(model, table, i).map(|(t,c)|qualified_col_name(&t,&c)).unwrap_or_else(||name.clone())
    }).collect()
}
fn combinator_schema(columns: &[String]) -> Result<(), String> {
    let mut names = HashSet::new();
    if columns.is_empty() || columns.len() > 256 || columns.iter().any(|c| !names.insert(c.to_lowercase())) {
        return Err("Table combinator requires unique columns and a bounded nonempty schema".into());
    }
    Ok(())
}
fn push_combined(rows: &mut Vec<Vec<DaxValue>>, left: &[DaxValue], right: impl IntoIterator<Item=DaxValue>, width: usize) -> Result<(), String> {
    if rows.len() >= COMBINATOR_MAX_ROWS || (rows.len()+1).saturating_mul(width) > COMBINATOR_MAX_CELLS {
        return Err("DAX table combinator output exceeds row/cell limit".into());
    }
    let mut row = left.to_vec();
    row.extend(right);
    if row.len()!=width {return Err("Table combinator row width differs from schema".into());}
    rows.push(row);
    Ok(())
}

// Natural joins use strict typed equality, not the legacy rounded numeric
// filter key: integers, decimals, currency, dates and text stay distinct.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum JoinKey { Blank, Bool(bool), Int(i64), Decimal(u64), Currency(i64), Date(u64), Text(String) }
fn exact_join_key(value: &DaxValue) -> Result<JoinKey, String> {
    let bits = |n: f64| if n.is_finite() { Ok(if n==0.0 {0} else {n.to_bits()}) } else {Err("Non-finite natural join key".to_string())};
    Ok(match value {
        DaxValue::Blank => JoinKey::Blank, DaxValue::Boolean(b) => JoinKey::Bool(*b),
        DaxValue::Integer(n) => JoinKey::Int(*n), DaxValue::Decimal(n) => JoinKey::Decimal(bits(*n)?),
        DaxValue::Currency(n) => JoinKey::Currency(*n), DaxValue::DateTime(n) => JoinKey::Date(bits(*n)?),
        DaxValue::Text(s) => JoinKey::Text(s.to_lowercase()),
    })
}
// Reuse the DashCraft GROUPBY design: partition visible source rows once,
// bind the current subset in a private table variable, and evaluate X
// aggregators without introducing SUMMARIZE's implicit context transition.
fn eval_groupby<'a>(args:&[Expr],model:&'a DaxModel,ctx:&FilterContext,row_stack:&[RowContext<'_>],vars:&VarScope)
 ->Result<(TableEval<'a>,Vec<usize>,FilterContext),String>{
    let source=args.first().ok_or("GROUPBY requires a table")?;
    let (base,indices,_)=eval_table_expr(source,model,ctx,row_stack,vars)?;
    let table=base.as_ref();
    let qualified=combinator_columns(model,table);
    let mut keys=Vec::new();let mut columns=Vec::new();let mut types=Vec::new();let mut pos=1;
    while let Some(expr)=args.get(pos){
        let index=match expr{
            Expr::TableColRef{table:t,column:c}=>row_col_idx(table,t,c).ok_or("GROUPBY requires a direct source column")?,
            Expr::BracketRef(c)=>bare_col_idx(table,c).ok_or("GROUPBY requires a direct source column")?,
            _=>break,
        };
        keys.push(index);columns.push(qualified[index].clone());types.push(table.col_types[index]);pos+=1;
    }
    let extensions=parse_name_expr_pairs("GROUPBY",&args[pos..])?;
    for (name,expr) in &extensions{
        match expr{
            Expr::Call{name:fun,args:a} if a.len()==2 && matches!(fun.to_ascii_uppercase().as_str(),
                "SUMX"|"AVERAGEX"|"MINX"|"MAXX"|"COUNTX"|"COUNTAX"|"PRODUCTX"|"GEOMEANX"|"STDEVX.S"|"STDEVX.P"|"VARX.S"|"VARX.P")
                && matches!(&a[0],Expr::Call{name,args} if name.eq_ignore_ascii_case("CURRENTGROUP")&&args.is_empty())=>{},
            _=>return Err("GROUPBY extensions must be supported X aggregators over CURRENTGROUP()".into()),
        }
        columns.push(name.clone());types.push(ColumnType::Text);
    }
    combinator_schema(&columns)?;
    let mut groups:Vec<(Vec<DaxValue>,Vec<usize>)>=Vec::new();
    let mut lookup:HashMap<Vec<JoinKey>,usize>=HashMap::new();
    for index in indices{
        let row=table.rows.get(index).ok_or("GROUPBY source row missing")?;
        let values=keys.iter().map(|&i|row.get(i).cloned().ok_or("GROUPBY source width mismatch")).collect::<Result<Vec<_>,_>>()?;
        let key=values.iter().map(exact_join_key).collect::<Result<Vec<_>,_>>()?;
        let g=if let Some(&g)=lookup.get(&key){g}else{
            if groups.len()>=COMBINATOR_MAX_ROWS||(groups.len()+1).saturating_mul(columns.len())>COMBINATOR_MAX_CELLS{return Err("GROUPBY group budget exceeded".into());}
            let g=groups.len();lookup.insert(key,g);groups.push((values,Vec::new()));g
        };
        groups[g].1.push(index);
    }
    let mut rows=Vec::with_capacity(groups.len());
    for (mut values,indices) in groups{
        if !extensions.is_empty(){
            let subset=DaxTableData{name:table.name.clone(),columns:table.columns.clone(),col_index:table.col_index.clone(),col_types:table.col_types.clone(),rows:indices.iter().map(|&i|table.rows[i].clone()).collect(),sort_by_columns:table.sort_by_columns.clone(),is_calculated:false};
            let mut local=vars.clone();local.insert("<currentgroup>".into(),VarValue::Table(std::sync::Arc::new(subset)));
            for (_,expr) in &extensions{values.push(evaluate_scoped(expr,model,ctx,row_stack,&local)?);}
        }
        rows.push(values);
    }
    for i in keys.len()..columns.len(){ types[i]=normalize_table_column(&mut rows,i,types[i])?; }
    let n=rows.len();let mut result=synth_table(virtual_name(model,"__groupby"),columns,rows);result.col_types=types;
    Ok((TableEval::Owned(result),(0..n).collect(),ctx.clone()))
}

fn eval_table_combinator<'a>(
    name: &str, args: &[Expr], model: &'a DaxModel, ctx: &FilterContext,
    row_stack: &[RowContext<'_>], vars: &VarScope,
) -> Result<(TableEval<'a>, Vec<usize>, FilterContext), String> {
    if args.len()!=2 { return Err(format!("{name} requires exactly two table arguments")); }
    let (left, li, _) = eval_table_expr(&args[0],model,ctx,row_stack,vars)?;
    let left = left.as_ref();
    let mut columns = combinator_columns(model,left);
    let mut types = left.col_types.clone();
    let mut rows = Vec::new();
    if matches!(name,"GENERATE"|"GENERATEALL") {
        let mut right_schema: Option<(Vec<String>,Vec<ColumnType>)> = None;
        for &idx in &li {
            let mut stack = row_stack.to_vec();
            stack.push(RowContext {table:left,row_idx:idx});
            let (right, ri, _) = eval_table_expr(&args[1],model,ctx,&stack,vars)?;
            let right = right.as_ref();
            let schema = (combinator_columns(model,right),right.col_types.clone());
            if let Some(previous)=&right_schema {
                if previous != &schema { return Err(format!("{name} right schema varies by row")); }
            } else {
                columns.extend(schema.0.iter().cloned());
                types.extend(schema.1.iter().copied());
                combinator_schema(&columns)?;
                right_schema=Some(schema);
            }
            if ri.is_empty() && name=="GENERATEALL" {
                push_combined(&mut rows,&left.rows[idx],std::iter::repeat_n(DaxValue::Blank,right.columns.len()),columns.len())?;
            }
            for j in ri {
                push_combined(&mut rows,&left.rows[idx],right.rows[j].iter().cloned(),columns.len())?;
            }
        }
        if right_schema.is_none() {
            let (right,_,_)=eval_table_expr(&args[1],model,ctx,row_stack,vars)?;
            columns.extend(combinator_columns(model,right.as_ref()));
            types.extend(right.as_ref().col_types.iter().copied());
        }
    } else {
        let (right,ri,_)=eval_table_expr(&args[1],model,ctx,row_stack,vars)?;
        let right=right.as_ref();
        let bare = |n: &str| split_qualified_col(n).map(|(_,c)|c.to_lowercase()).unwrap_or_else(||n.to_lowercase());
        let mut keys=Vec::new();
        for (i,c) in left.columns.iter().enumerate() {
            let matches:Vec<usize>=right.columns.iter().enumerate().filter_map(|(j,d)|(bare(c)==bare(d)).then_some(j)).collect();
            if matches.len()>1 {return Err("Ambiguous natural join key".into());}
            if let Some(&j)=matches.first() {
                let ll=column_lineage(model,left,i).map(|(t,c)|(t.to_lowercase(),c.to_lowercase()));
                let rl=column_lineage(model,right,j).map(|(t,c)|(t.to_lowercase(),c.to_lowercase()));
                if ll!=rl || keys.iter().any(|&(_,r)|r==j) {return Err("Incompatible or ambiguous natural join lineage".into());}
                // Synthetic projections may advertise Text metadata regardless of
                // actual cells. Validate nonblank value kinds using native values.
                let mut kinds=HashSet::new();
                for v in li.iter().map(|&n|&left.rows[n][i]).chain(ri.iter().map(|&n|&right.rows[n][j])) {
                    if !v.is_blank() {kinds.insert(std::mem::discriminant(v));}
                }
                if kinds.len()>1 {return Err("Natural join keys require identical value types".into());}
                keys.push((i,j));
            }
        }
        if keys.is_empty(){return Err("Natural join requires common column names".into());}
        let keep:Vec<usize>=(0..right.columns.len()).filter(|j|!keys.iter().any(|&(_,r)|r==*j)).collect();
        let rc=combinator_columns(model,right);
        for &j in &keep {columns.push(rc[j].clone());types.push(right.col_types[j]);}
        combinator_schema(&columns)?;
        if ri.len().saturating_mul(keys.len())>COMBINATOR_MAX_CELLS {return Err("Natural join index exceeds cell limit".into());}
        let mut index:HashMap<Vec<JoinKey>,Vec<usize>>=HashMap::new();
        for j in ri {
            let key=keys.iter().map(|&(_,r)|exact_join_key(&right.rows[j][r])).collect::<Result<Vec<_>,_>>()?;
            index.entry(key).or_default().push(j);
        }
        for i in li {
            let key=keys.iter().map(|&(l,_)|exact_join_key(&left.rows[i][l])).collect::<Result<Vec<_>,_>>()?;
            if let Some(matches)=index.get(&key) {
                for &j in matches {
                    push_combined(&mut rows,&left.rows[i],keep.iter().map(|&k|right.rows[j][k].clone()),columns.len())?;
                }
            } else if name=="NATURALLEFTOUTERJOIN" {
                push_combined(&mut rows,&left.rows[i],std::iter::repeat_n(DaxValue::Blank,keep.len()),columns.len())?;
            }
        }
    }
    combinator_schema(&columns)?;
    let mut result=synth_table(virtual_name(model,&format!("__{name}_result")),columns,rows);
    result.col_types=types;
    let n=result.rows.len();
    Ok((TableEval::Owned(result),(0..n).collect(),ctx.clone()))
}

/// Builds an in-memory (synthetic) table, indexing column names case-insensitively.
pub(super) fn synth_table(name: String, columns: Vec<String>, rows: Vec<Vec<DaxValue>>) -> DaxTableData {
    let col_index = columns.iter().enumerate().map(|(i, c)| (c.to_lowercase(), i)).collect();
    let col_types = vec![ColumnType::Text; columns.len()];
    DaxTableData { name, columns, col_index, col_types, rows, sort_by_columns: HashMap::new(), is_calculated: false }
}

/// Column naming convention for synthetic tables whose columns come from *different* model
/// tables (SUMMARIZE group-by columns, CROSSJOIN): the column is stored as `Table[Column]`,
/// which keeps its lineage so `Table[Column]` lookups and context transition still work.
pub(super) fn qualified_col_name(table: &str, column: &str) -> String {
    format!("{}[{}]", table, column)
}

pub(super) fn split_qualified_col(name: &str) -> Option<(&str, &str)> {
    let inner = name.strip_suffix(']')?;
    let open = inner.find('[')?;
    Some((&inner[..open], &inner[open + 1..]))
}

/// Index of `table[column]` within a row-context table: a table named `table` matches the
/// bare column name; any table may also carry it as a qualified `table[column]` column.
pub(super) fn row_col_idx(tbl: &DaxTableData, table: &str, column: &str) -> Option<usize> {
    if tbl.name.eq_ignore_ascii_case(table) {
        if let Some(idx) = tbl.get_col_idx(column) {
            return Some(idx);
        }
    }
    tbl.get_col_idx(&qualified_col_name(table, column))
}

/// Index of a bare `[column]` reference: exact name first, then a qualified `T[column]`.
pub(super) fn bare_col_idx(tbl: &DaxTableData, column: &str) -> Option<usize> {
    tbl.get_col_idx(column).or_else(|| {
        tbl.columns.iter().position(|c| {
            split_qualified_col(c).is_some_and(|(_, bare)| bare.eq_ignore_ascii_case(column))
        })
    })
}

/// The model `(table, column)` a row-context column originates from, if any. Extension
/// columns (ADDCOLUMNS/SUMMARIZE "name" pairs, SELECTCOLUMNS) have no lineage.
pub(super) fn column_lineage(model: &DaxModel, tbl: &DaxTableData, idx: usize) -> Option<(String, String)> {
    let col = tbl.columns.get(idx)?;
    let (t, c) = split_qualified_col(col).unwrap_or((tbl.name.as_str(), col.as_str()));
    let mt = model.get_table(t)?;
    let cidx = mt.get_col_idx(c)?;
    Some((mt.name.clone(), mt.columns[cidx].clone()))
}

/// Context transition for one row, narrowing only columns that have model lineage.
pub(super) fn apply_lineage_transition(model: &DaxModel, ctx: &FilterContext, rc: &RowContext<'_>) -> FilterContext {
    let mut next = ctx.clone();
    for idx in 0..rc.table.columns.len() {
        if let Some((t, c)) = column_lineage(model, rc.table, idx) {
            let mut set = HashSet::new();
            set.insert(rc.table.rows[rc.row_idx][idx].value_key());
            next.set_column_filter(&t, &c, set);
        }
    }
    next
}

/// Parses trailing `"name", expression` pairs (SUMMARIZE / ADDCOLUMNS / SELECTCOLUMNS).
pub(super) fn parse_name_expr_pairs<'e>(fname: &str, pairs: &'e [Expr]) -> Result<Vec<(String, &'e Expr)>, String> {
    if !pairs.len().is_multiple_of(2) {
        return Err(format!("{}: esperados pares (\"nome\", expressão)", fname));
    }
    pairs
        .chunks(2)
        .map(|pair| match &pair[0] {
            Expr::Text(n) => Ok((n.clone(), &pair[1])),
            _ => Err(format!("{}: nome de coluna deve ser texto entre aspas", fname)),
        })
        .collect()
}

/// SUMMARIZE(table, groupBy_col..., ["name", expr]...): distinct combinations of the group-by
/// columns over the visible rows of `table` (group-by columns may live in tables reached via
/// many-to-one relationships). Extension columns are evaluated once per group, in the filter
/// context of that group (context transition over the group-by values).
pub(super) fn eval_summarize<'a>(
    args: &[Expr],
    model: &'a DaxModel,
    ctx: &FilterContext,
    row_stack: &[RowContext<'_>],
    vars: &VarScope,
) -> Result<(TableEval<'a>, Vec<usize>, FilterContext), String> {
    let (base, base_indices, base_ctx) = eval_table_expr(&args[0], model, ctx, row_stack, vars)?;
    let base_t = base.as_ref();
    let mut group_cols: Vec<(String, String)> = Vec::new();
    let mut pos = 1;
    while let Some(Expr::TableColRef { table, column }) = args.get(pos) {
        group_cols.push((table.clone(), column.clone()));
        pos += 1;
    }
    let extensions = parse_name_expr_pairs("SUMMARIZE", &args[pos..])?;

    // Per group-by column: Some(idx) when it's a column of the base table itself, None when it
    // must be fetched through relationships (RELATED-style lookup).
    let mut sources = Vec::with_capacity(group_cols.len());
    for (t, c) in &group_cols {
        let direct = row_col_idx(base_t, t, c);
        if direct.is_none() && model.get_table(t).and_then(|mt| mt.get_col_idx(c)).is_none() {
            return Err(format!("SUMMARIZE: coluna '{}[{}]' não encontrada", t, c));
        }
        sources.push(direct);
    }

    let mut seen = HashSet::new();
    let mut group_rows: Vec<Vec<DaxValue>> = Vec::new();
    for &r_idx in &base_indices {
        let rc = RowContext { table: base_t, row_idx: r_idx };
        let row: Vec<DaxValue> = group_cols
            .iter()
            .zip(&sources)
            .map(|((t, c), src)| match src {
                Some(cidx) => base_t.rows[r_idx][*cidx].clone(),
                None => resolve_related(model, &rc, t, c).unwrap_or(DaxValue::Blank),
            })
            .collect();
        let key = row.iter().map(|v| v.canonical_key()).collect::<Vec<_>>().join("\u{1}");
        if seen.insert(key) {
            group_rows.push(row);
        }
    }

    let mut columns: Vec<String> = group_cols.iter().map(|(t, c)| qualified_col_name(t, c)).collect();
    let mut groups = synth_table("SUMMARIZE".to_string(), columns.clone(), group_rows);
    if !extensions.is_empty() {
        let mut ext_values: Vec<Vec<DaxValue>> = Vec::with_capacity(groups.rows.len());
        for g_idx in 0..groups.rows.len() {
            let rc = RowContext { table: &groups, row_idx: g_idx };
            let group_ctx = apply_lineage_transition(model, &base_ctx, &rc);
            let mut stack = row_stack.to_vec();
            stack.push(rc);
            let mut vals = Vec::with_capacity(extensions.len());
            for (_, e) in &extensions {
                vals.push(evaluate_scoped(e, model, &group_ctx, &stack, vars)?);
            }
            ext_values.push(vals);
        }
        columns.extend(extensions.iter().map(|(n, _)| n.clone()));
        let rows = groups.rows.into_iter().zip(ext_values).map(|(mut g, e)| {
            g.extend(e);
            g
        });
        groups = synth_table("SUMMARIZE".to_string(), columns, rows.collect());
    }
    let n = groups.rows.len();
    Ok((TableEval::Owned(groups), (0..n).collect(), base_ctx))
}

/// ADDCOLUMNS(table, "name", expr, ...) keeps every row/column of `table` and appends the
/// computed columns; SELECTCOLUMNS(table, "name", expr, ...) keeps only the computed columns
/// (no de-duplication). Each expression is evaluated in the row context of the source row.
pub(super) fn eval_add_select_columns<'a>(
    keep_base: bool,
    args: &[Expr],
    model: &'a DaxModel,
    ctx: &FilterContext,
    row_stack: &[RowContext<'_>],
    vars: &VarScope,
) -> Result<(TableEval<'a>, Vec<usize>, FilterContext), String> {
    let fname = if keep_base { "ADDCOLUMNS" } else { "SELECTCOLUMNS" };
    let (base, base_indices, base_ctx) = eval_table_expr(&args[0], model, ctx, row_stack, vars)?;
    let base_t = base.as_ref();
    let extensions = parse_name_expr_pairs(fname, &args[1..])?;

    let mut columns = if keep_base { base_t.columns.clone() } else { Vec::new() };
    for (n, _) in &extensions {
        if columns.iter().any(|c| c.eq_ignore_ascii_case(n)) {
            return Err(format!("{}: coluna '{}' duplicada", fname, n));
        }
        columns.push(n.clone());
    }
    let mut rows = Vec::with_capacity(base_indices.len());
    for &r_idx in &base_indices {
        let mut row = if keep_base { base_t.rows[r_idx].clone() } else { Vec::new() };
        let mut stack = row_stack.to_vec();
        stack.push(RowContext { table: base_t, row_idx: r_idx });
        for (_, e) in &extensions {
            row.push(evaluate_scoped(e, model, &base_ctx, &stack, vars)?);
        }
        rows.push(row);
    }
    // ADDCOLUMNS keeps the base name so base columns keep their lineage.
    let name = if keep_base { base_t.name.clone() } else { "SELECTCOLUMNS".to_string() };
    let n = rows.len();
    Ok((TableEval::Owned(synth_table(name, columns, rows)), (0..n).collect(), base_ctx))
}

/// Physical tables and the row-filtering table functions (FILTER/TOPN/CALCULATETABLE/
/// RELATEDTABLE). Physical tables are borrowed from the model; FILTER/TOPN keep whatever
/// table their input evaluated to (borrowed or synthetic) and only narrow its row indices,
/// so they compose with every other table expression.
pub(super) fn eval_base_table_expr<'a>(
    expr: &Expr,
    model: &'a DaxModel,
    ctx: &FilterContext,
    row_stack: &[RowContext<'_>],
    vars: &VarScope,
) -> Result<(TableEval<'a>, Vec<usize>, FilterContext), String> {
    let model_table = |tname: &str| {
        model
            .get_table(tname)
            .ok_or_else(|| format!("Tabela '{}' não encontrada", tname))
    };
    match expr {
        Expr::Ident(tname) => {
            let tbl = model_table(tname)?;
            let indices = model.get_visible_row_indices(tname, ctx);
            Ok((TableEval::Borrowed(tbl), indices, ctx.clone()))
        }
        Expr::Call { name, args } if name.eq_ignore_ascii_case("RELATEDTABLE") => {
            let tname = extract_table_name(args.first())?;
            let tbl = model_table(&tname)?;
            let Some(rc) = row_stack.last() else {
                let indices = model.get_visible_row_indices(&tname, ctx);
                return Ok((TableEval::Borrowed(tbl), indices, ctx.clone()));
            };
            // Find the active relationship where the current row's table is the "one"
            // side (rel.to_table) and the target is the "many" side (rel.from_table).
            let rel = model.relationships.iter().find(|r| {
                r.is_active
                    && r.to_table.eq_ignore_ascii_case(&rc.table.name)
                    && r.from_table.eq_ignore_ascii_case(&tname)
            });
            let indices = if let Some(rel) = rel {
                match (rc.table.get_col_idx(&rel.to_column), tbl.get_col_idx(&rel.from_column)) {
                    (Some(to_cidx), Some(from_cidx)) => {
                        let key = rc.table.rows[rc.row_idx][to_cidx].canonical_key();
                        model
                            .get_visible_row_indices(&tname, ctx)
                            .into_iter()
                            .filter(|&i| tbl.rows[i][from_cidx].canonical_key() == key)
                            .collect()
                    }
                    _ => Vec::new(),
                }
            } else {
                Vec::new()
            };
            Ok((TableEval::Borrowed(tbl), indices, ctx.clone()))
        }
        Expr::Call { name, args } if name.eq_ignore_ascii_case("CALCULATETABLE") => {
            if args.is_empty() {
                return Err("CALCULATETABLE requer ao menos 1 argumento".to_string());
            }
            let next_ctx = calculate_context_for_args(&args[1..], model, ctx, row_stack, vars)?;
            eval_table_expr(&args[0], model, &next_ctx, &[], vars)
        }
        // ALL/VALUES/DISTINCT over a single column are materialized in `eval_table_expr`;
        // here only the whole-table forms remain.
        Expr::Call { name, args } if name.eq_ignore_ascii_case("ALL") || name.eq_ignore_ascii_case("ALLSELECTED") => {
            let tname = extract_table_name(args.first())?;
            let tbl = model_table(&tname)?;
            if name.eq_ignore_ascii_case("ALLSELECTED") {
                let shadow = ctx.shadow_ctx();
                let mut restored = ctx.clone();
                let tl = tbl.name.to_lowercase();
                match shadow.filters.get(&tl) {
                    Some(cols) => {
                        restored.filters.insert(tl.clone(), cols.clone());
                    }
                    None => {
                        restored.filters.remove(&tl);
                    }
                }
                restored.tuple_filters.retain(|tf| tf.table != tl);
                restored
                    .tuple_filters
                    .extend(shadow.tuple_filters.iter().filter(|tf| tf.table == tl).cloned());
                return Ok((TableEval::Borrowed(tbl), security_visible_indices(model, tbl, ctx), restored));
            }
            let mut cleared_ctx = ctx.clone();
            cleared_ctx.clear_table(&tbl.name);
            for rel in &model.relationships {
                if rel.is_active && rel.from_table.eq_ignore_ascii_case(&tbl.name) {
                    cleared_ctx.clear_table(&rel.to_table);
                }
            }
            Ok((TableEval::Borrowed(tbl), security_visible_indices(model, tbl, ctx), cleared_ctx))
        }
        Expr::Call { name, args } if name.eq_ignore_ascii_case("VALUES") || name.eq_ignore_ascii_case("DISTINCT") => {
            let tname = extract_table_name(args.first())?;
            let tbl = model_table(&tname)?;
            let indices = model.get_visible_row_indices(&tname, ctx);
            // Blank member (VALUES only, see `has_orphan_member`): append one
            // synthetic all-BLANK row, unless the table itself is directly
            // filtered (a direct filter on any of its columns can never match it).
            if name.eq_ignore_ascii_case("VALUES") {
                let has_direct_filter = ctx
                    .filters
                    .get(&tbl.name.to_lowercase())
                    .is_some_and(|m| m.values().any(|s| !s.is_empty()));
                if !has_direct_filter && model.has_orphan_member(&tbl.name) {
                    let mut rows: Vec<Vec<DaxValue>> = indices.iter().map(|&i| tbl.rows[i].clone()).collect();
                    rows.push(vec![DaxValue::Blank; tbl.columns.len()]);
                    let n = rows.len();
                    let synth = DaxTableData { is_calculated: false, 
                        name: tbl.name.clone(),
                        columns: tbl.columns.clone(),
                        col_index: tbl.col_index.clone(),
                        col_types: tbl.col_types.clone(),
                        rows,
                        sort_by_columns: tbl.sort_by_columns.clone(),
                    };
                    return Ok((TableEval::Owned(synth), (0..n).collect(), ctx.clone()));
                }
            }
            Ok((TableEval::Borrowed(tbl), indices, ctx.clone()))
        }
        Expr::Call { name, args } if name.eq_ignore_ascii_case("TOPN") => {
            if args.len() < 2 {
                return Err("TOPN requer (N, tabela, [ordem])".to_string());
            }
            let top_n = evaluate_scoped(&args[0], model, ctx, row_stack, vars)?
                .as_f64()
                .unwrap_or(0.0)
                .max(0.0) as usize;
            let (tbl, indices, base_ctx) = eval_table_expr(&args[1], model, ctx, row_stack, vars)?;
            if top_n == 0 {
                return Ok((tbl, Vec::new(), base_ctx));
            }
            let ascending = args.get(3).is_some_and(|e| matches!(e, Expr::Ident(s) if s.eq_ignore_ascii_case("ASC")));
            let Some(ord_expr) = args.get(2) else {
                return Ok((tbl, indices.into_iter().take(top_n).collect(), base_ctx));
            };
            let mut scored: Vec<(usize, DaxValue)> = Vec::with_capacity(indices.len());
            for r_idx in indices {
                let mut next_stack = row_stack.to_vec();
                next_stack.push(RowContext { table: tbl.as_ref(), row_idx: r_idx });
                let val = evaluate_scoped(ord_expr, model, &base_ctx, &next_stack, vars)?;
                scored.push((r_idx, val));
            }
            scored.sort_by(|a, b| {
                let ord = compare_dax_values(&a.1, &b.1).cmp(&0);
                if ascending { ord } else { ord.reverse() }
            });
            // TOPN includes ties at the N-th boundary value, so the result can have
            // more than N rows (per the official TOPN semantics).
            let kept: Vec<usize> = if scored.len() > top_n {
                let boundary = scored[top_n - 1].1.clone();
                scored
                    .into_iter()
                    .enumerate()
                    .filter(|(i, (_, v))| *i < top_n || v.dax_equals(&boundary))
                    .map(|(_, (idx, _))| idx)
                    .collect()
            } else {
                scored.into_iter().map(|(i, _)| i).collect()
            };
            Ok((tbl, kept, base_ctx))
        }
        Expr::Call { name, args } if name.eq_ignore_ascii_case("FILTER") => {
            if args.len() < 2 {
                return Err("FILTER requer (tabela, condição)".to_string());
            }
            let (tbl, indices, base_ctx) = eval_table_expr(&args[0], model, ctx, row_stack, vars)?;
            let mut kept = Vec::new();
            for r_idx in indices {
                let mut next_stack = row_stack.to_vec();
                next_stack.push(RowContext { table: tbl.as_ref(), row_idx: r_idx });
                let cond = evaluate_scoped(&args[1], model, &base_ctx, &next_stack, vars)?;
                if cond.as_bool() {
                    kept.push(r_idx);
                }
            }
            Ok((tbl, kept, base_ctx))
        }
        _ => Err("Expressão de tabela não suportada neste iterador".to_string()),
    }
}

/// Multi-column `VALUES`/`DISTINCT`/`ALL`/`ALLSELECTED` over columns of the same model table.
fn eval_multicol_table_fn<'a>(
    upper: &str,
    args: &[Expr],
    model: &'a DaxModel,
    ctx: &FilterContext,
) -> Result<(TableEval<'a>, Vec<usize>, FilterContext), String> {
    let mut cols: Vec<String> = Vec::with_capacity(args.len());
    let mut table_name: Option<String> = None;
    for a in args {
        let Expr::TableColRef { table, column } = a else {
            return Err(format!("{}: esperado Tabela[Coluna]", upper));
        };
        match &table_name {
            None => table_name = Some(table.clone()),
            Some(first) if !first.eq_ignore_ascii_case(table) => {
                return Err(format!("{}: todas as colunas devem ser da mesma tabela", upper));
            }
            _ => {}
        }
        cols.push(column.clone());
    }
    let table_name = table_name.unwrap_or_default();
    let tbl = model
        .get_table(&table_name)
        .ok_or_else(|| format!("Tabela '{}' não encontrada", table_name))?;
    let mut cidxs = Vec::with_capacity(cols.len());
    let mut col_types = Vec::with_capacity(cols.len());
    for c in &cols {
        let idx = tbl
            .get_col_idx(c)
            .ok_or_else(|| format!("Coluna '{}[{}]' não encontrada", table_name, c))?;
        cidxs.push(idx);
        col_types.push(tbl.col_types.get(idx).copied().unwrap_or(ColumnType::Text));
    }

    let (source_indices, base_ctx): (Vec<usize>, FilterContext) =
        if upper == "VALUES" || upper == "DISTINCT" {
            (model.get_visible_row_indices(&tbl.name, ctx), ctx.clone())
        } else if upper == "ALLSELECTED" {
            let shadow = ctx.shadow_ctx();
            let mut restored = ctx.clone();
            let tl = tbl.name.to_lowercase();
            for c in &cols {
                match shadow.filters.get(&tl).and_then(|m| m.get(&c.to_lowercase())) {
                    Some(v) => restored.set_column_filter(&tbl.name, c, v.clone()),
                    None => restored.clear_column(&tbl.name, c),
                }
            }
            (model.get_visible_row_indices(&tbl.name, &restored), restored)
        } else {
            let mut cleared = ctx.clone();
            for c in &cols {
                cleared.clear_column(&tbl.name, c);
            }
            (security_visible_indices(model, tbl, ctx), cleared)
        };

    let mut seen = HashSet::new();
    let mut rows = Vec::new();
    for r_idx in source_indices {
        let vals: Vec<DaxValue> = cidxs.iter().map(|&ci| tbl.rows[r_idx][ci].clone()).collect();
        let key = vals
            .iter()
            .map(|v| v.canonical_key())
            .collect::<Vec<_>>()
            .join("\u{1}");
        if seen.insert(key) {
            rows.push(vals);
        }
    }

    let qual_cols: Vec<String> = cols
        .iter()
        .map(|c| qualified_col_name(&tbl.name, c))
        .collect();
    let col_index = qual_cols
        .iter()
        .enumerate()
        .map(|(i, c)| (c.to_lowercase(), i))
        .collect();
    let n = rows.len();
    let synth = DaxTableData { is_calculated: false, 
        name: tbl.name.clone(),
        columns: qual_cols,
        col_index,
        col_types,
        rows,
        sort_by_columns: HashMap::new(),
    };
    Ok((TableEval::Owned(synth), (0..n).collect(), base_ctx))
}

fn build_calendar_range(name: &str, range: Option<(i64, i64)>) -> Result<DaxTableData, String> {
    let mut col_index = HashMap::new();
    col_index.insert("date".to_string(), 0);
    let rows = match range {
        None => Vec::new(),
        Some((start, end)) => {
            if start > end {
                return Err(format!("{}: data inicial maior que data final", name));
            }
            let len = (end - start + 1).clamp(0, 100_000) as usize;
            (0..len)
                .map(|offset| vec![DaxValue::DateTime((start + offset as i64) as f64)])
                .collect()
        }
    };
    Ok(DaxTableData { is_calculated: false, 
        name: name.to_string(),
        columns: vec!["Date".to_string()],
        col_index,
        col_types: vec![ColumnType::Date],
        rows,
        sort_by_columns: HashMap::new(),
    })
}

/// `CALENDAR(start_date, end_date)`
fn eval_calendar<'a>(
    args: &[Expr],
    model: &'a DaxModel,
    ctx: &FilterContext,
    row_stack: &[RowContext<'_>],
    vars: &VarScope,
) -> Result<(TableEval<'a>, Vec<usize>, FilterContext), String> {
    if args.len() < 2 {
        return Err("CALENDAR requer (start_date, end_date)".to_string());
    }
    let start_s = evaluate_scoped(&args[0], model, ctx, row_stack, vars)?.as_date_serial();
    let end_s = evaluate_scoped(&args[1], model, ctx, row_stack, vars)?.as_date_serial();
    let range = match (start_s, end_s) {
        (Some(s), Some(e)) if s.is_finite() && e.is_finite() => {
            Some((s.floor() as i64, e.floor() as i64))
        }
        _ => None,
    };
    let tbl = build_calendar_range("CALENDAR", range)?;
    let n = tbl.rows.len();
    Ok((TableEval::Owned(tbl), (0..n).collect(), ctx.clone()))
}

/// `CALENDARAUTO([fiscal_year_end_month])`
fn eval_calendarauto<'a>(
    args: &[Expr],
    model: &'a DaxModel,
    ctx: &FilterContext,
    row_stack: &[RowContext<'_>],
    vars: &VarScope,
) -> Result<(TableEval<'a>, Vec<usize>, FilterContext), String> {
    let fm: u32 = match args.first() {
        None | Some(Expr::Blank) => 12,
        Some(e) => {
            let v = evaluate_scoped(e, model, ctx, row_stack, vars)?;
            if v.is_blank() {
                12
            } else {
                let n = v.as_f64().unwrap_or(0.0).round() as i64;
                if !(1..=12).contains(&n) {
                    return Err("CALENDARAUTO: mês fiscal deve estar entre 1 e 12".to_string());
                }
                n as u32
            }
        }
    };

    let mut min_day: Option<i64> = None;
    let mut max_day: Option<i64> = None;
    for (tkey, tbl) in model.tables.iter() {
        // dax.guide/calendarauto: "CALENDARAUTO ignores calculated tables and
        // calculated columns" -- a calculated table (CALENDAR/CALENDARAUTO/
        // SUMMARIZE/... materialized, or a TMDL `calculated` partition) must
        // never contribute to the min/max date scan, or CALENDARAUTO would
        // see its own (or another calculated table's) generated date column.
        if tbl.is_calculated {
            continue;
        }
        let calc_cols = model.calculated_columns.get(tkey);
        for (cidx, cty) in tbl.col_types.iter().enumerate() {
            if calc_cols.is_some_and(|set| set.contains(&tbl.columns[cidx].to_lowercase())) {
                continue;
            }
            if *cty != ColumnType::Date {
                continue;
            }
            for row in &tbl.rows {
                if let Some(s) = row[cidx].as_date_serial().filter(|x| x.is_finite()) {
                    let d = s.floor() as i64;
                    min_day = Some(min_day.map_or(d, |m| m.min(d)));
                    max_day = Some(max_day.map_or(d, |m| m.max(d)));
                }
            }
        }
    }

    let range = match (min_day, max_day) {
        (Some(mn), Some(mx)) => {
            let (min_y, min_m, _) = functions::serial_to_civil(mn as f64);
            let (max_y, max_m, _) = functions::serial_to_civil(mx as f64);
            if fm == 12 {
                let start = functions::civil_to_serial(min_y, 1, 1) as i64;
                let end = functions::civil_to_serial(max_y, 12, 31) as i64;
                Some((start, end))
            } else {
                let start_y = if min_m <= fm { min_y - 1 } else { min_y };
                let start = functions::civil_to_serial(start_y, fm + 1, 1) as i64;
                let end_y = if max_m <= fm { max_y } else { max_y + 1 };
                let end = (functions::civil_to_serial(end_y, fm + 1, 1) as i64) - 1;
                Some((start, end))
            }
        }
        _ => None,
    };

    let tbl = build_calendar_range("CALENDARAUTO", range)?;
    let n = tbl.rows.len();
    Ok((TableEval::Owned(tbl), (0..n).collect(), ctx.clone()))
}

/// `SUMMARIZECOLUMNS(groupBy_col..., [filterTable...], ["name", expr]...)`
fn eval_summarizecolumns<'a>(
    args: &[Expr],
    model: &'a DaxModel,
    ctx: &FilterContext,
    row_stack: &[RowContext<'_>],
    vars: &VarScope,
) -> Result<(TableEval<'a>, Vec<usize>, FilterContext), String> {
    let mut g_end = 0;
    let mut group_cols: Vec<(String, String)> = Vec::new();
    while let Some(Expr::TableColRef { table, column }) = args.get(g_end) {
        group_cols.push((table.clone(), column.clone()));
        g_end += 1;
    }

    // Trailing extension pairs `("name", expr)`.
    let ext_start = (g_end..=args.len())
        .find(|&i| {
            (args.len() - i).is_multiple_of(2)
                && (i..args.len())
                    .step_by(2)
                    .all(|k| matches!(args[k], Expr::Text(_)))
        })
        .unwrap_or(args.len());

    let filter_args = &args[g_end..ext_start];
    let extensions = parse_name_expr_pairs("SUMMARIZECOLUMNS", &args[ext_start..])?;

    let mut eval_ctx = ctx.clone();
    for f in filter_args {
        apply_calculate_modifier(f, model, ctx, &mut eval_ctx, row_stack, vars)?;
    }

    if group_cols.is_empty() {
        let col_names: Vec<String> = extensions.iter().map(|(n, _)| n.clone()).collect();
        if extensions.is_empty() {
            return Ok((
                TableEval::Owned(synth_table("SUMMARIZECOLUMNS".into(), col_names, Vec::new())),
                Vec::new(),
                eval_ctx,
            ));
        }
        let mut vals = Vec::with_capacity(extensions.len());
        for (_, e) in &extensions {
            vals.push(evaluate_scoped(e, model, &eval_ctx, row_stack, vars)?);
        }
        let rows = if vals.iter().all(DaxValue::is_blank) {
            Vec::new()
        } else {
            vec![vals]
        };
        let n = rows.len();
        return Ok((
            TableEval::Owned(synth_table("SUMMARIZECOLUMNS".into(), col_names, rows)),
            (0..n).collect(),
            eval_ctx,
        ));
    }

    // Group requested columns by source table to form distinct visible combinations per table,
    // then take the Cartesian product across distinct tables mapped back to original column order.
    let mut table_order: Vec<String> = Vec::new();
    let mut by_table: HashMap<String, Vec<(usize, usize)>> = HashMap::new(); // table_lower -> [(orig_pos, tbl_cidx)]
    let mut group_types = Vec::with_capacity(group_cols.len());
    for (pos, (t, c)) in group_cols.iter().enumerate() {
        let mt = model
            .get_table(t)
            .ok_or_else(|| format!("SUMMARIZECOLUMNS: tabela '{}' não encontrada", t))?;
        let cidx = mt
            .get_col_idx(c)
            .ok_or_else(|| format!("SUMMARIZECOLUMNS: coluna '{}[{}]' não encontrada", t, c))?;
        group_types.push(mt.col_types.get(cidx).copied().unwrap_or(ColumnType::Text));
        let tl = mt.name.to_lowercase();
        if !by_table.contains_key(&tl) {
            table_order.push(mt.name.clone());
        }
        by_table.entry(tl).or_default().push((pos, cidx));
    }

    let mut per_table_tuples: Vec<(Vec<usize>, Vec<Vec<DaxValue>>)> =
        Vec::with_capacity(table_order.len());
    for tname in &table_order {
        let tbl = model.get_table(tname).unwrap();
        let cols_spec = &by_table[&tname.to_lowercase()];
        let orig_positions: Vec<usize> = cols_spec.iter().map(|&(p, _)| p).collect();
        let cidxs: Vec<usize> = cols_spec.iter().map(|&(_, ci)| ci).collect();
        let mut seen = HashSet::new();
        let mut tuples = Vec::new();
        for r_idx in model.get_visible_row_indices(tname, &eval_ctx) {
            let tup: Vec<DaxValue> = cidxs.iter().map(|&ci| tbl.rows[r_idx][ci].clone()).collect();
            let key = tup
                .iter()
                .map(|v| v.canonical_key())
                .collect::<Vec<_>>()
                .join("\u{1}");
            if seen.insert(key) {
                tuples.push(tup);
            }
        }
        // v0.12 Frente B: a fact row whose relationship key matches NO row
        // of `tname` at all (an orphan) attributes to the dimension's
        // blank member — same correction as `query_planner::collect_sorted_entries`
        // — so SUMMARIZECOLUMNS must show an all-BLANK tuple for this
        // table too, unless one already exists (e.g. a literal blank
        // group-by value) or the blank member itself is filtered out.
        let all_blank_already_present = tuples.iter().any(|t| t.iter().all(DaxValue::is_blank));
        if !all_blank_already_present
            && model.blank_member_visible(&tname.to_lowercase(), &eval_ctx)
            && super::super::query_planner::relationship_orphans_exist(model, &eval_ctx, tname)
        {
            tuples.push(vec![DaxValue::Blank; cidxs.len()]);
        }
        per_table_tuples.push((orig_positions, tuples));
    }

    let max_combos = 100_000usize;
    let mut combos: Vec<Vec<DaxValue>> = vec![vec![DaxValue::Blank; group_cols.len()]];
    for (orig_positions, tuples) in &per_table_tuples {
        if tuples.is_empty() {
            combos.clear();
            break;
        }
        let mut next = Vec::with_capacity((combos.len() * tuples.len()).min(max_combos));
        'outer: for base_row in &combos {
            for tup in tuples {
                if next.len() >= max_combos {
                    break 'outer;
                }
                let mut r = base_row.clone();
                for (&pos, val) in orig_positions.iter().zip(tup.iter()) {
                    r[pos] = val.clone();
                }
                next.push(r);
            }
        }
        combos = next;
    }

    let mut columns: Vec<String> = group_cols
        .iter()
        .map(|(t, c)| qualified_col_name(t, c))
        .collect();
    let mut groups = DaxTableData { is_calculated: false, 
        name: "SUMMARIZECOLUMNS".to_string(),
        columns: columns.clone(),
        col_index: columns
            .iter()
            .enumerate()
            .map(|(i, c)| (c.to_lowercase(), i))
            .collect(),
        col_types: group_types.clone(),
        rows: combos,
        sort_by_columns: HashMap::new(),
    };

    if !extensions.is_empty() {
        let mut kept_rows = Vec::with_capacity(groups.rows.len());
        for g_idx in 0..groups.rows.len() {
            let rc = RowContext {
                table: &groups,
                row_idx: g_idx,
            };
            let group_ctx = apply_lineage_transition(model, &eval_ctx, &rc);
            let mut stack = row_stack.to_vec();
            stack.push(rc);
            let mut ext_vals = Vec::with_capacity(extensions.len());
            for (_, e) in &extensions {
                ext_vals.push(evaluate_scoped(e, model, &group_ctx, &stack, vars)?);
            }
            if ext_vals.iter().any(|v| !v.is_blank()) {
                let mut full_row = groups.rows[g_idx].clone();
                full_row.extend(ext_vals);
                kept_rows.push(full_row);
            }
        }
        columns.extend(extensions.iter().map(|(n, _)| n.clone()));
        group_types.extend(vec![ColumnType::Decimal; extensions.len()]);
        groups = DaxTableData { is_calculated: false, 
            name: "SUMMARIZECOLUMNS".to_string(),
            col_index: columns
                .iter()
                .enumerate()
                .map(|(i, c)| (c.to_lowercase(), i))
                .collect(),
            columns,
            col_types: group_types,
            rows: kept_rows,
            sort_by_columns: HashMap::new(),
        };
    }

    let n = groups.rows.len();
    Ok((TableEval::Owned(groups), (0..n).collect(), eval_ctx))
}

// DATATABLE has no dependency on the current model or filter context.
// Reuse the native typed values; no CSV/text-search interpretation.
fn eval_datatable(args:&[Expr])->Result<DaxTableData,String>{
    fn literal(expr:&Expr)->Result<DaxValue,String>{
        match expr{
            Expr::Blank=>Ok(DaxValue::Blank),
            Expr::Number(n) if n.is_finite()=>Ok(DaxValue::number_smart(*n)),
            Expr::Text(s)=>Ok(DaxValue::Text(s.clone())),
            Expr::Boolean(b)=>Ok(DaxValue::Boolean(*b)),
            Expr::Unary{op,expr}=>{
                let Expr::Number(n)=expr.as_ref() else{return Err("DATATABLE unary operand must be numeric literal".into());};
                let n=match op{UnaryOp::Neg=>-*n,UnaryOp::Pos=>*n,_=>return Err("Unsupported DATATABLE unary operator".into())};
                if !n.is_finite(){return Err("Invalid DATATABLE number".into());}
                Ok(DaxValue::number_smart(n))
            }
            Expr::Call{name,args} if name.eq_ignore_ascii_case("BLANK")&&args.is_empty()=>Ok(DaxValue::Blank),
            Expr::Call{name,args} if name.eq_ignore_ascii_case("DATE")&&args.len()==3=>{
                let mut values=Vec::new();
                for a in args{
                    let Expr::Number(n)=a else{return Err("DATATABLE DATE requires literal arguments".into());};
                    if !n.is_finite()||n.fract()!=0.0||*n<0.0||*n>9999.0{return Err("Invalid DATATABLE DATE literal".into());}
                    values.push(*n as i32);
                }
                let(y,m,d)=(values[0],values[1],values[2]);
                let y=if y<100{y+1900}else{y};
                if !(1..=12).contains(&m)||!(1..=31).contains(&d){return Err("Invalid DATATABLE date".into());}
                let serial=functions::civil_to_serial(y,m as u32,d as u32);
                if functions::serial_to_civil(serial)!=(y,m as u32,d as u32){return Err("Invalid DATATABLE calendar date".into());}
                Ok(DaxValue::DateTime(serial))
            }
            _=>Err("DATATABLE values must be supported constants, not model expressions".into())
        }
    }
    fn coerce(value:DaxValue,kind:ColumnType)->Result<DaxValue,String>{
        if value.is_blank(){return Ok(value);}
        let converted=match (kind,value){
            (ColumnType::Text,DaxValue::Text(s))=>DaxValue::Text(s),
            (ColumnType::Boolean,DaxValue::Boolean(b))=>DaxValue::Boolean(b),
            (ColumnType::Integer,DaxValue::Integer(n))=>DaxValue::Integer(n),
            (ColumnType::Decimal,DaxValue::Integer(n))=>DaxValue::Decimal(n as f64),
            (ColumnType::Decimal,DaxValue::Decimal(n)) if n.is_finite()=>DaxValue::Decimal(n),
            (ColumnType::Currency,v @ (DaxValue::Integer(_)|DaxValue::Decimal(_)))=>{
                let scaled=v.as_f64().unwrap()*10_000.0;
                // The inherited literal lexer stores f64. Refuse values
                // beyond the exact integer envelope rather than round them.
                if !scaled.is_finite()||scaled.abs()>9_007_199_254_740_991.0||(scaled-scaled.round()).abs()>1e-5{
                    return Err("DATATABLE currency outside exact four-decimal range".into());
                }
                DaxValue::Currency(scaled.round() as i64)
            }
            (ColumnType::Date,DaxValue::DateTime(n))=>DaxValue::DateTime(n),
            (ColumnType::Date,DaxValue::Text(s))=>DaxValue::DateTime(functions::parse_iso_to_serial(&s).ok_or("Invalid DATATABLE date literal")?),
            _=>return Err("DATATABLE constant does not match declared column type".into()),
        };
        Ok(converted)
    }
    let Some((data,defs))=args.split_last() else{return Err("DATATABLE requires definitions and rows".into());};
    if defs.is_empty()||defs.len()%2!=0||defs.len()>512{return Err("Invalid DATATABLE column definitions".into());}
    let mut columns=Vec::new();let mut types=Vec::new();let mut col_index=HashMap::new();
    for pair in defs.chunks_exact(2){
        let(Expr::Text(name),Expr::Ident(kind))=(&pair[0],&pair[1]) else{return Err("DATATABLE requires literal column names and type keywords".into());};
        if name.is_empty()||name.len()>512||col_index.insert(name.to_lowercase(),columns.len()).is_some(){return Err("Invalid or duplicate DATATABLE column".into());}
        let kind=match kind.to_ascii_uppercase().as_str(){
            "INTEGER"=>ColumnType::Integer,"DOUBLE"=>ColumnType::Decimal,"STRING"=>ColumnType::Text,
            "BOOLEAN"=>ColumnType::Boolean,"CURRENCY"=>ColumnType::Currency,"DATETIME"=>ColumnType::Date,
            _=>return Err("Unsupported DATATABLE type".into()),
        };
        columns.push(name.clone());types.push(kind);
    }
    let Expr::Call{name,args:rows}=data else{return Err("DATATABLE requires brace-delimited rows".into());};
    if name!="__DATATABLE_LITERAL"||rows.len()>1_000_000||rows.len().saturating_mul(columns.len())>8_000_000{return Err("Invalid DATATABLE rows or budget exceeded".into());}
    let mut out=Vec::with_capacity(rows.len());
    for row in rows{
        let Expr::Call{name,args:cells}=row else{return Err("DATATABLE requires a brace-delimited row".into());};
        if name!="__DATATABLE_LITERAL"||cells.len()!=columns.len(){return Err("DATATABLE row width differs from schema".into());}
        out.push(cells.iter().zip(&types).map(|(e,t)|coerce(literal(e)?,*t)).collect::<Result<Vec<_>,String>>()?);
    }
    Ok(DaxTableData{name:"__datatable".into(),columns,col_index,col_types:types,rows:out,sort_by_columns:HashMap::new(),is_calculated:false})
}

#[cfg(test)]
mod datatable_regression{
    use super::*;
    #[test]
    fn typed_datatable_materializes_values_without_model_access(){
        let model=DaxModel::new();
        let expression=r#"DATATABLE("Id", INTEGER, "Label", STRING, "Enabled", BOOLEAN, "Price", CURRENCY, "Day", DATETIME, {{1,"a,b",TRUE,12.3456,DATE(2025,6,9)},{-2,BLANK(),FALSE,-1.25,BLANK()}})"#;
        let table=super::super::evaluate_table_ast("Typed",&parse_dax(expression).unwrap(),&model,&FilterContext::default()).unwrap();
        assert_eq!(table.col_types,vec![ColumnType::Integer,ColumnType::Text,ColumnType::Boolean,ColumnType::Currency,ColumnType::Date]);
        assert_eq!(table.rows[0],vec![DaxValue::Integer(1),DaxValue::Text("a,b".into()),DaxValue::Boolean(true),DaxValue::Currency(123456),DaxValue::DateTime(functions::civil_to_serial(2025,6,9))]);
        assert_eq!(table.rows[1][1],DaxValue::Blank);
        assert_eq!(table.rows[1][3],DaxValue::Currency(-12500));
    }
    #[test]
    fn native_model_sync_and_table_variables_use_datatable(){
        let mut model=DaxModel::new();
        model.sync_from_payload(crate::dax::DaxModelSyncPayload{
            tables:vec![crate::dax::DaxTableInput{name:"Lookup".into(),is_calculated:true,
                expression:Some(r#"DATATABLE("Id",INTEGER,{{1},{2}})"#.into()),..Default::default()}],
            relationships:vec![],measures:vec![],functions:vec![]
        });
        assert!(model.calculated_errors.is_empty(),"{:?}",model.calculated_errors);
        assert_eq!(model.evaluate_dax("SUM(Lookup[Id])",&FilterContext::default()).unwrap().as_f64(),Some(3.0));
        assert_eq!(model.evaluate_dax(r#"VAR T=DATATABLE("Id",INTEGER,{{1},{2}}) RETURN COUNTROWS(T)"#,&FilterContext::default()).unwrap().as_f64(),Some(2.0));
    }
    #[test]
    fn rejects_bad_width_duplicate_names_and_nonconstant_expressions(){
        let model=DaxModel::new();
        for src in [r#"DATATABLE("A",INTEGER,{{1,2}})"#,r#"DATATABLE("A",INTEGER,"a",INTEGER,{{1,2}})"#,r#"DATATABLE("A",INTEGER,{{[Measure]}})"#,r#"DATATABLE("A",INTEGER,{{1.5}})"#]{
            let expr=parse_dax(src).unwrap();
            assert!(super::super::evaluate_table_ast("Bad",&expr,&model,&FilterContext::default()).is_err(),"{src}");
        }
    }
}

// Anonymous constructors evaluate scalar expressions in the original row
// and filter context. They carry no model lineage.
fn eval_constructor(args:&[Expr],model:&DaxModel,ctx:&FilterContext,row_stack:&[RowContext<'_>],vars:&VarScope)->Result<DaxTableData,String>{
    let mut rows=Vec::with_capacity(args.len());
    let mut width=None;
    for arg in args{
        let Expr::Call{name,args:cells}=arg else{return Err("Invalid table row".into());};
        if name!="__TABLE_TUPLE"||cells.is_empty()||cells.len()>256||width.is_some_and(|w|w!=cells.len()){
            return Err("Table constructor rows require equal width".into());
        }
        width=Some(cells.len());
        if args.len().saturating_mul(cells.len())>8_000_000{return Err("Table constructor cell limit exceeded".into());}
        rows.push(cells.iter().map(|cell|evaluate_scoped(cell,model,ctx,row_stack,vars)).collect::<Result<Vec<_>,String>>()?);
    }
    let width=width.unwrap_or(1);
    let columns:Vec<String>=(0..width).map(|i|if width==1{"Value".into()}else{format!("Value{}",i+1)}).collect();
    let types=(0..width).map(|i|normalize_table_column(&mut rows,i,ColumnType::Text)).collect::<Result<Vec<_>,_>>()?;
    let col_index=columns.iter().enumerate().map(|(i,c)|(c.to_lowercase(),i)).collect();
    Ok(DaxTableData{name:virtual_name(model,"__anonymous_constructor"),columns,col_index,col_types:types,rows,sort_by_columns:HashMap::new(),is_calculated:false})
}

#[cfg(test)]
mod constructor_regression{
    use super::*;
    #[test]
    fn constructor_rows_variables_and_tuple_membership(){
        let model=DaxModel::new();let ctx=FilterContext::default();
        for (src,want) in [
            ("COUNTROWS({1,2,3})",3.0),
            ("VAR T={ (1, 10), (2, 20) } RETURN SUMX(T,[Value2])",30.0),
            ("IF((1,10) IN {(1,10),(2,20)},1,0)",1.0),
            ("IF((1,20) IN {(1,10),(2,20)},1,0)",0.0),
            ("IF(BLANK() IN {0},1,0)",0.0),
            ("IF(0 IN {BLANK()},1,0)",0.0),
        ]{assert_eq!(model.evaluate_dax(src,&ctx).unwrap().as_f64(),Some(want),"{src}");}
        assert!(model.evaluate_dax("COUNTROWS({(1,2),3})",&ctx).is_err());
        assert!(model.evaluate_dax("COUNTROWS(UNION({1},{(1,2)}))",&ctx).is_err());
    }
    #[test]
    fn anonymous_constructor_uses_scalar_variable_and_typed_rows(){
        let model=DaxModel::new();
        let table=super::super::evaluate_table_ast("T",&parse_dax("VAR A=2 RETURN {(A,1.5),(A+1,2)}").unwrap(),&model,&FilterContext::default()).unwrap();
        assert_eq!(table.columns,vec!["Value1","Value2"]);
        assert_eq!(table.col_types,vec![ColumnType::Integer,ColumnType::Decimal]);
        assert_eq!(table.rows[1],vec![DaxValue::Integer(3),DaxValue::Decimal(2.0)]);
    }
}
