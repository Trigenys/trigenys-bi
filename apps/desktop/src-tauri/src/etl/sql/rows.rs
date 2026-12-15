// v0.12 Rodada 3, Frente G: dividido de `etl/sql.rs` (refatoracao pura; so moveu codigo).

use super::*;

pub(super) fn compile_rows_step(_ctx: &mut CompileCtx<'_>, chain: &Chain, p: String, vis: Vec<String>, kind: &StepKind) -> Result<String, String> {
    Ok(match kind {
        StepKind::FilterRows { condition } => sel(
            &chain.passthrough(),
            &p,
            &format!("WHERE COALESCE({}, FALSE)", cond_sql(chain, condition)?),
        ),

        StepKind::SelectWhile { condition, from_end, remove } => {
            // bool_and over the ordered prefix stops matching after the first false.
            // Traverse descending for the suffix, preserve original row order in output.
            let predicate=cond_sql(chain,condition)?;
            let direction=if *from_end{"DESC"}else{"ASC"};
            let negate=if *remove{"NOT "}else{""};
            sel(&chain.passthrough(),&p,&format!(
                "QUALIFY {negate}bool_and(COALESCE({predicate}, FALSE)) OVER (ORDER BY {} {direction} ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW)",qi(ROW_IDX)))
        }

        StepKind::RemoveBlankRows => {
            if vis.is_empty() {
                return Ok(sel(&chain.passthrough(), &p, ""));
            }
            let blank: Vec<String> = chain
                .visible()
                .iter()
                .map(|c| {
                    let x = qi(&c.name);
                    if cat_of(&c.ty) == Cat::Text {
                        format!("({x} IS NULL OR {x} = '')", x = x)
                    } else {
                        format!("({} IS NULL)", x)
                    }
                })
                .collect();
            sel(&chain.passthrough(), &p, &format!("WHERE NOT ({})", blank.join(" AND ")))
        }

        StepKind::RemoveRowsWithErrors { columns } => {
            let flags: Vec<String> = match columns {
                Some(cols) => {
                    let mut f = Vec::new();
                    for c in cols {
                        chain.require(c)?;
                        if chain.has_flag(c) {
                            f.push(flag_name(c));
                        }
                    }
                    f
                }
                None => vis.iter().filter(|c| chain.has_flag(c)).map(|c| flag_name(c)).collect(),
            };
            if flags.is_empty() {
                sel(&chain.passthrough(), &p, "")
            } else {
                let conds: Vec<String> = flags.iter().map(|f| format!("NOT COALESCE({}, FALSE)", qi(f))).collect();
                sel(&chain.passthrough(), &p, &format!("WHERE {}", conds.join(" AND ")))
            }
        }

        StepKind::KeepTopRows { count }
        | StepKind::RemoveTopRows { count }
        | StepKind::KeepBottomRows { count }
        | StepKind::RemoveBottomRows { count } => {
            let (dir, cmp) = match kind {
                StepKind::KeepTopRows { .. } => ("ASC", "<="),
                StepKind::RemoveTopRows { .. } => ("ASC", ">"),
                StepKind::KeepBottomRows { .. } => ("DESC", "<="),
                _ => ("DESC", ">"),
            };
            sel(
                &chain.passthrough(),
                &p,
                &format!("QUALIFY row_number() OVER (ORDER BY {} {}) {} {}", qi(ROW_IDX), dir, cmp, count),
            )
        }

        StepKind::RemoveDuplicates { columns } => {
            let cols = match columns {
                Some(c) => {
                    for x in c {
                        chain.require(x)?;
                    }
                    c.clone()
                }
                None => vis.clone(),
            };
            if cols.is_empty() {
                return Ok(sel(&chain.passthrough(), &p, ""));
            }
            sel(
                &chain.passthrough(),
                &p,
                &format!(
                    "QUALIFY row_number() OVER (PARTITION BY {} ORDER BY {}) = 1",
                    cols.iter().map(|c| qi(c)).collect::<Vec<_>>().join(", "),
                    qi(ROW_IDX)
                ),
            )
        }

        StepKind::Sort { by } => {
            if by.is_empty() {
                return Ok(sel(&chain.passthrough(), &p, ""));
            }
            let mut keys = Vec::new();
            for k in by {
                chain.require(&k.column)?;
                // M orders null before any value.
                keys.push(if k.descending {
                    format!("{} DESC NULLS LAST", qi(&k.column))
                } else {
                    format!("{} ASC NULLS FIRST", qi(&k.column))
                });
            }
            keys.push(qi(ROW_IDX));
            let mut items = vec![format!("row_number() OVER (ORDER BY {}) AS {}", keys.join(", "), qi(ROW_IDX))];
            items.extend(chain.passthrough().into_iter().skip(1));
            sel(&items, &p, "")
        }

        StepKind::ReverseRows => {
            let mut items = vec![format!("row_number() OVER (ORDER BY {} DESC) AS {}", qi(ROW_IDX), qi(ROW_IDX))];
            items.extend(chain.passthrough().into_iter().skip(1));
            sel(&items, &p, "")
        }

        StepKind::KeepRange { offset, count } | StepKind::RemoveRange { offset, count } => {
            let end=offset.saturating_add(*count);
            let negate=if matches!(kind,StepKind::RemoveRange{..}){"NOT "}else{""};
            sel(&chain.passthrough(),&p,&format!(
                "QUALIFY {negate}(row_number() OVER (ORDER BY {r}) > {offset} AND row_number() OVER (ORDER BY {r}) <= {end})",
                r=qi(ROW_IDX)))
        }

        StepKind::RemoveAlternateRows { offset, remove, keep } => {
            let cycle = remove.checked_add(*keep).ok_or("removeAlternateRows cycle exceeds u64")?;
            if cycle == 0 {
                return Err("removeAlternateRows: 'remove' + 'keep' deve ser maior que zero".into());
            }
            sel(
                &chain.passthrough(),
                &p,
                &format!(
                    "QUALIFY row_number() OVER (ORDER BY {r}) <= {o} OR ((row_number() OVER (ORDER BY {r}) - {o} - 1) % {cy}) >= {rm}",
                    r = qi(ROW_IDX),
                    o = offset,
                    cy = cycle,
                    rm = remove
                ),
            )
        }

        StepKind::KeepDuplicates { columns } => {
            let cols = match columns {
                Some(c) => {
                    for x in c {
                        chain.require(x)?;
                    }
                    c.clone()
                }
                None => vis.clone(),
            };
            if cols.is_empty() {
                return Ok(sel(&chain.passthrough(), &p, "WHERE FALSE"));
            }
            sel(
                &chain.passthrough(),
                &p,
                &format!(
                    "QUALIFY count(*) OVER (PARTITION BY {}) > 1",
                    cols.iter().map(|c| qi(c)).collect::<Vec<_>>().join(", ")
                ),
            )
        }

        StepKind::ReplaceErrors { replacements } => {
            let mut seen = HashSet::new();
            for r in replacements {
                chain.require(&r.column)?;
                if !seen.insert(r.column.clone()) {
                    return Err(format!("coluna '{}' repetida em replaceErrors", r.column));
                }
            }
            let mut items = vec![qi(ROW_IDX)];
            for c in chain.visible() {
                match replacements.iter().find(|r| r.column == c.name) {
                    Some(r) if chain.has_flag(&c.name) => {
                        let cat = cat_of(&c.ty);
                        if !(r.value.is_null() || cats_compatible(cat, scalar_cat(&r.value))) {
                            return Err(format!("valor de substituição incompatível com a coluna '{}'", c.name));
                        }
                        let x = qi(&c.name);
                        items.push(format!(
                            "(CASE WHEN COALESCE({f}, FALSE) THEN {v} ELSE {x} END) AS {x}",
                            f = qi(&flag_name(&c.name)),
                            v = lit_scalar(&r.value)?,
                            x = x
                        ));
                    }
                    _ => items.push(qi(&c.name)),
                }
            }
            for f in chain.flags() {
                let col = &f[ERR_PREFIX.len()..];
                if replacements.iter().any(|r| r.column == col) {
                    items.push(format!("FALSE AS {}", qi(&f)));
                } else {
                    items.push(qi(&f));
                }
            }
            sel(&items, &p, "")
        }

        StepKind::KeepRowsWithErrors { columns } => {
            let flags: Vec<String> = match columns {
                Some(cols) => {
                    let mut f = Vec::new();
                    for c in cols {
                        chain.require(c)?;
                        if chain.has_flag(c) {
                            f.push(flag_name(c));
                        }
                    }
                    f
                }
                None => vis.iter().filter(|c| chain.has_flag(c)).map(|c| flag_name(c)).collect(),
            };
            if flags.is_empty() {
                sel(&chain.passthrough(), &p, "WHERE FALSE")
            } else {
                let conds: Vec<String> = flags.iter().map(|f| format!("COALESCE({}, FALSE)", qi(f))).collect();
                sel(&chain.passthrough(), &p, &format!("WHERE {}", conds.join(" OR ")))
            }
        }

        _ => unreachable!("compile_rows_step: step kind nao pertence a esta familia"),
    })
}
