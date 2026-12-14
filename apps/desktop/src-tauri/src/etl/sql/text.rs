// v0.12 Rodada 3, Frente G: dividido de `etl/sql.rs` (refatoracao pura; so moveu codigo).

use super::*;

pub(super) fn compile_text_step(_ctx: &mut CompileCtx<'_>, chain: &Chain, p: String, vis: Vec<String>, kind: &StepKind) -> Result<String, String> {
    Ok(match kind {
        StepKind::ReplaceValues {
            columns,
            find,
            replace,
            match_entire_cell,
        } => {
            for c in columns {
                chain.require(c)?;
            }
            let mut items = vec![qi(ROW_IDX)];
            for c in chain.visible() {
                if !columns.contains(&c.name) {
                    items.push(qi(&c.name));
                    continue;
                }
                let x = qi(&c.name);
                let cat = cat_of(&c.ty);
                let expr = if *match_entire_cell {
                    let matches = if find.is_null() {
                        Some(format!("{} IS NULL", x))
                    } else if cats_compatible(cat, scalar_cat(find)) {
                        Some(format!("{} IS NOT DISTINCT FROM {}", x, lit_scalar(find)?))
                    } else {
                        None
                    };
                    match matches {
                        None => x.clone(),
                        Some(m) => {
                            if replace.is_null() || cats_compatible(cat, scalar_cat(replace)) {
                                format!("(CASE WHEN {} THEN {} ELSE {} END)", m, lit_scalar(replace)?, x)
                            } else {
                                // Mixed types: the column becomes text (M would hold both).
                                let rep = match replace {
                                    Scalar::Number(n) => lit_str(&crate::etl::m_parse::format_m_number(*n)),
                                    Scalar::Bool(b) => lit_str(if *b { "true" } else { "false" }),
                                    other => lit_scalar(other)?,
                                };
                                format!("(CASE WHEN {} THEN {} ELSE {} END)", m, rep, to_text(&x, cat, INVARIANT))
                            }
                        }
                    }
                } else {
                    let (Scalar::Text(f), Scalar::Text(r)) = (find, replace) else {
                        return Err("Replacer.ReplaceText exige valores de texto".into());
                    };
                    if !matches!(cat, Cat::Text | Cat::Null | Cat::Other) {
                        return Err(format!(
                            "Replacer.ReplaceText exige coluna de texto ('{}' é {})",
                            c.name,
                            etl_type_name(&c.ty)
                        ));
                    }
                    if f.is_empty() {
                        x.clone()
                    } else {
                        format!("replace({}, {}, {})", x, lit_str(f), lit_str(r))
                    }
                };
                items.push(format!("{} AS {}", expr, x));
            }
            items.extend(chain.flags().iter().map(|f| qi(f)));
            sel(&items, &p, "")
        }

        StepKind::FillDown { columns } | StepKind::FillUp { columns } => {
            for c in columns {
                chain.require(c)?;
            }
            let down = matches!(kind, StepKind::FillDown { .. });
            let mut items = vec![qi(ROW_IDX)];
            for n in &vis {
                if columns.contains(n) {
                    let w = if down {
                        format!(
                            "last_value({} IGNORE NULLS) OVER (ORDER BY {} ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW)",
                            qi(n),
                            qi(ROW_IDX)
                        )
                    } else {
                        format!(
                            "first_value({} IGNORE NULLS) OVER (ORDER BY {} ROWS BETWEEN CURRENT ROW AND UNBOUNDED FOLLOWING)",
                            qi(n),
                            qi(ROW_IDX)
                        )
                    };
                    items.push(format!("{} AS {}", w, qi(n)));
                } else {
                    items.push(qi(n));
                }
            }
            items.extend(chain.flags().iter().map(|f| qi(f)));
            sel(&items, &p, "")
        }

        StepKind::TextTransform { columns, func } => {
            for c in columns {
                chain.require(c)?;
            }
            let mut items = vec![qi(ROW_IDX)];
            for c in chain.visible() {
                if !columns.contains(&c.name) {
                    items.push(qi(&c.name));
                    continue;
                }
                let t = to_text(&qi(&c.name), cat_of(&c.ty), INVARIANT);
                let e = match func {
                    TextFn::Upper => format!("upper({})", t),
                    TextFn::Lower => format!("lower({})", t),
                    TextFn::Proper => proper_sql(&t),
                    TextFn::Trim => trim_ws_sql(&t),
                    TextFn::Clean => clean_sql(&t),
                };
                items.push(format!("{} AS {}", e, qi(&c.name)));
            }
            items.extend(chain.flags().iter().map(|f| qi(f)));
            sel(&items, &p, "")
        }

        _ => unreachable!("compile_text_step: step kind nao pertence a esta familia"),
    })
}
