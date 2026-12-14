// v0.12 Rodada 3, Frente G: dividido de `etl/sql.rs` (refatoracao pura; so moveu codigo).

use super::*;

pub(super) fn compile_pivot_step(ctx: &mut CompileCtx<'_>, chain: &Chain, p: String, vis: Vec<String>, kind: &StepKind) -> Result<String, String> {
    Ok(match kind {
        StepKind::PromoteHeaders => {
            if vis.is_empty() {
                return Ok(sel(&chain.passthrough(), &p, ""));
            }
            let probe_cols: Vec<String> = chain
                .visible()
                .iter()
                .enumerate()
                .map(|(i, c)| {
                    format!(
                        "{} AS {}",
                        to_text(&qi(&c.name), cat_of(&c.ty), INVARIANT),
                        qi(&format!("h{}", i))
                    )
                })
                .collect();
            let probe = chain.select(&probe_cols.join(", "), &format!("ORDER BY {} LIMIT 1", qi(ROW_IDX)));
            let res = execute_select_query(ctx.conn, &probe).map_err(|e| clean_err(&e))?;
            let Some(first) = res.rows.first() else {
                return Ok(sel(&chain.passthrough(), &p, ""));
            };
            let mut used: HashSet<String> = HashSet::new();
            let mut new_names = Vec::new();
            for (i, old) in vis.iter().enumerate() {
                // Null/empty or reserved header values keep the current name.
                let h = match first.get(&format!("h{}", i)) {
                    Some(JsonValue::String(s)) if check_user_name(s).is_ok() => s.clone(),
                    _ => old.clone(),
                };
                let mut name = h.clone();
                let mut k = 1;
                while used.contains(&name.to_lowercase()) || check_user_name(&name).is_err() {
                    name = format!("{}_{}", h, k);
                    k += 1;
                }
                used.insert(name.to_lowercase());
                new_names.push(name);
            }
            let mut items = vec![qi(ROW_IDX)];
            for (old, new) in vis.iter().zip(&new_names) {
                items.push(format!("{} AS {}", qi(old), qi(new)));
                if chain.has_flag(old) {
                    items.push(format!("{} AS {}", qi(&flag_name(old)), qi(&flag_name(new))));
                }
            }
            sel(
                &items,
                &p,
                &format!("WHERE {r} > (SELECT min({r}) FROM {p})", r = qi(ROW_IDX), p = p),
            )
        }

        StepKind::DemoteHeaders => {
            if vis.is_empty() {
                return Ok(sel(&chain.passthrough(), &p, ""));
            }
            let col_names: Vec<String> = (1..=vis.len()).map(|i| format!("Column{}", i)).collect();
            let header_cols: Vec<String> = vis
                .iter()
                .zip(&col_names)
                .map(|(n, c)| format!("{} AS {}", lit_str(n), qi(c)))
                .collect();
            let header_select = format!(
                "SELECT (SELECT min({r}) FROM {p}) - 1 AS {r}, {cols}",
                r = qi(ROW_IDX),
                p = p,
                cols = header_cols.join(", ")
            );
            let mut data_items = vec![qi(ROW_IDX)];
            for (n, c) in vis.iter().zip(&col_names) {
                let info = chain.col(n).unwrap();
                data_items.push(format!("{} AS {}", to_text(&qi(n), cat_of(&info.ty), INVARIANT), qi(c)));
            }
            let data_select = sel(&data_items, &p, "");
            format!("{} UNION ALL BY NAME {}", header_select, data_select)
        }

        StepKind::Transpose => {
            const MAX_CELLS: usize = 10_000;
            if vis.is_empty() {
                return Ok(sel(&chain.passthrough(), &p, "WHERE FALSE"));
            }
            let count_sql = chain.select("count(*)", "");
            let row_count: i64 = ctx
                .conn
                .query_row(&count_sql, [], |r| r.get(0))
                .map_err(|e| clean_err(&e.to_string()))?;
            let row_count = row_count.max(0) as usize;
            if row_count.saturating_mul(vis.len()) > MAX_CELLS {
                return Err(format!("tabela grande demais para transpor (limite de {} células)", MAX_CELLS));
            }
            if row_count == 0 {
                let rows: Vec<String> = (1..=vis.len()).map(|i| format!("({})", i)).collect();
                return Ok(format!(
                    "SELECT * FROM (VALUES {}) AS __t({})",
                    rows.join(", "),
                    qi(ROW_IDX)
                ));
            }
            let col_names: Vec<String> = (1..=row_count).map(|i| format!("Column{}", i)).collect();
            let mut text_cols: Vec<String> = Vec::new();
            for n in &vis {
                let info = chain.col(n).unwrap();
                text_cols.push(to_text(&qi(n), cat_of(&info.ty), INVARIANT));
            }
            let mut union_parts = Vec::new();
            for (oi, tcol) in text_cols.iter().enumerate() {
                let mut row_items = vec![format!("{} AS {}", oi + 1, qi(ROW_IDX))];
                for (k, cn) in col_names.iter().enumerate().take(row_count) {
                    row_items.push(format!(
                        "(SELECT {} FROM {} ORDER BY {} LIMIT 1 OFFSET {}) AS {}",
                        tcol,
                        p,
                        qi(ROW_IDX),
                        k,
                        qi(cn)
                    ));
                }
                union_parts.push(format!("SELECT {}", row_items.join(", ")));
            }
            union_parts.join(" UNION ALL BY NAME ")
        }

        StepKind::UnpivotOtherColumns {
            keep,
            attribute_column,
            value_column,
        } => {
            for k in keep {
                chain.require(k)?;
            }
            let keep_ordered: Vec<String> = vis.iter().filter(|n| keep.contains(n)).cloned().collect();
            let others: Vec<String> = vis.iter().filter(|n| !keep.contains(n)).cloned().collect();
            unpivot_sql(chain, &keep_ordered, &others, attribute_column, value_column)?
        }

        StepKind::UnpivotColumns {
            columns,
            attribute_column,
            value_column,
        } => {
            for c in columns {
                chain.require(c)?;
            }
            let keep_ordered: Vec<String> = vis.iter().filter(|n| !columns.contains(n)).cloned().collect();
            let others: Vec<String> = vis.iter().filter(|n| columns.contains(n)).cloned().collect();
            unpivot_sql(chain, &keep_ordered, &others, attribute_column, value_column)?
        }

        StepKind::Pivot {
            column,
            values_column,
            aggregation,
        } => {
            let pinfo = chain.require(column)?;
            chain.require(values_column)?;
            let ptext = to_text(&qi(column), cat_of(&pinfo.ty), INVARIANT);
            let probe = chain.select(
                &format!("{} AS \"v\", min({}) AS \"o\"", ptext, qi(ROW_IDX)),
                &format!(
                    "WHERE {} IS NOT NULL GROUP BY 1 ORDER BY \"o\" LIMIT {}",
                    qi(column),
                    MAX_PIVOT_VALUES + 1
                ),
            );
            let res = execute_select_query(ctx.conn, &probe).map_err(|e| clean_err(&e))?;
            if res.rows.len() > MAX_PIVOT_VALUES {
                return Err(format!("mais de {} valores distintos para dinamizar", MAX_PIVOT_VALUES));
            }
            let values: Vec<String> = res
                .rows
                .iter()
                .filter_map(|r| r.get("v").and_then(|v| v.as_str()).map(str::to_string))
                .collect();
            let keys: Vec<String> = vis
                .iter()
                .filter(|n| *n != column && *n != values_column)
                .cloned()
                .collect();
            let mut all = keys.clone();
            for v in &values {
                check_user_name(v)?;
                all.push(v.clone());
            }
            check_unique_ci(&all)?;
            let mut items = vec![format!("min({}) AS {}", qi(ROW_IDX), qi(ROW_IDX))];
            items.extend(keys.iter().map(|k| qi(k)));
            for v in &values {
                let filter = format!(" FILTER (WHERE {} = {})", ptext, lit_str(v));
                items.push(format!(
                    "{} AS {}",
                    agg_sql(*aggregation, Some(values_column), &filter, &[])?,
                    qi(v)
                ));
            }
            let group = if keys.is_empty() {
                String::new()
            } else {
                format!("GROUP BY {}", keys.iter().map(|k| qi(k)).collect::<Vec<_>>().join(", "))
            };
            sel(&items, &p, &group)
        }

        _ => unreachable!("compile_pivot_step: step kind nao pertence a esta familia"),
    })
}
fn unpivot_sql(
    chain: &Chain,
    keep: &[String],
    cols: &[String],
    attr: &str,
    value: &str,
) -> Result<String, String> {
    check_user_name(attr)?;
    check_user_name(value)?;
    let mut all = keep.to_vec();
    all.push(attr.to_string());
    all.push(value.to_string());
    check_unique_ci(&all)?;
    let p = chain.last_cte();
    let keep_q: Vec<String> = keep.iter().map(|k| qi(k)).collect();
    if cols.is_empty() {
        let mut items = vec![qi(ROW_IDX)];
        items.extend(keep_q);
        items.push(format!("CAST(NULL AS VARCHAR) AS {}", qi(attr)));
        items.push(format!("CAST(NULL AS VARCHAR) AS {}", qi(value)));
        return Ok(sel(&items, &p, "WHERE FALSE"));
    }
    let cats: Vec<(String, Cat, String)> = cols
        .iter()
        .map(|c| {
            let info = chain.col(c).unwrap();
            (c.clone(), cat_of(&info.ty), info.ty.clone())
        })
        .collect();
    let same_type = cats.windows(2).all(|w| w[0].2 == w[1].2);
    let structs: Vec<String> = cats
        .iter()
        .enumerate()
        .map(|(i, (c, cat, _))| {
            let v = if same_type { qi(c) } else { to_text(&qi(c), *cat, INVARIANT) };
            format!("{{'a': {}, 'o': {}, 'v': {}}}", lit_str(c), i, v)
        })
        .collect();
    let mut inner = vec![qi(ROW_IDX)];
    inner.extend(keep_q.iter().cloned());
    inner.push(format!("unnest([{}]) AS \"__u\"", structs.join(", ")));
    let mut outer = vec![format!(
        "row_number() OVER (ORDER BY {}, struct_extract(\"__u\", 'o')) AS {}",
        qi(ROW_IDX),
        qi(ROW_IDX)
    )];
    outer.extend(keep_q);
    outer.push(format!("struct_extract(\"__u\", 'a') AS {}", qi(attr)));
    outer.push(format!("struct_extract(\"__u\", 'v') AS {}", qi(value)));
    Ok(format!(
        "SELECT {} FROM ({}) AS __x WHERE struct_extract(\"__u\", 'v') IS NOT NULL",
        outer.join(", "),
        sel(&inner, &p, "")
    ))
}

// ---------------------------------------------------------------------------
// Coverage tests: the SQL-generation helpers below are the engine's main
// defense against SQL injection (every user-controlled identifier/value
// passes through `quote_ident`/`lit_str`/`lit_scalar`/`check_user_name`
// before it's spliced into generated SQL), so they're tested directly with
// adversarial inputs rather than only through end-to-end ETL runs.
// ---------------------------------------------------------------------------
