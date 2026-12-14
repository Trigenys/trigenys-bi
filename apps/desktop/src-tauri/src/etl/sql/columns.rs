// v0.12 Rodada 3, Frente G: dividido de `etl/sql.rs` (refatoracao pura; so moveu codigo).

use super::*;

pub(super) fn compile_columns_step(_ctx: &mut CompileCtx<'_>, chain: &Chain, p: String, vis: Vec<String>, kind: &StepKind) -> Result<String, String> {
    Ok(match kind {
        StepKind::RenameColumns { renames } => {
            let mut map: Vec<(String, String)> = Vec::new();
            for (old, new) in renames {
                chain.require(old)?;
                check_user_name(new)?;
                if map.iter().any(|(o, _)| o == old) {
                    return Err(format!("coluna '{}' renomeada duas vezes", old));
                }
                map.push((old.clone(), new.clone()));
            }
            let final_names: Vec<String> = vis
                .iter()
                .map(|n| map.iter().find(|(o, _)| o == n).map(|(_, nn)| nn.clone()).unwrap_or(n.clone()))
                .collect();
            check_unique_ci(&final_names)?;
            let mut items = vec![qi(ROW_IDX)];
            for (old, new) in vis.iter().zip(&final_names) {
                items.push(format!("{} AS {}", qi(old), qi(new)));
                if chain.has_flag(old) {
                    items.push(format!("{} AS {}", qi(&flag_name(old)), qi(&flag_name(new))));
                }
            }
            sel(&items, &p, "")
        }

        StepKind::RemoveColumns { columns } => {
            for c in columns {
                chain.require(c)?;
            }
            let mut items = vec![qi(ROW_IDX)];
            for n in &vis {
                if !columns.contains(n) {
                    items.push(qi(n));
                    if chain.has_flag(n) {
                        items.push(qi(&flag_name(n)));
                    }
                }
            }
            sel(&items, &p, "")
        }

        StepKind::SelectColumns { columns } => {
            check_unique_ci(columns)?;
            let mut items = vec![qi(ROW_IDX)];
            for c in columns {
                chain.require(c)?;
                items.push(qi(c));
                if chain.has_flag(c) {
                    items.push(qi(&flag_name(c)));
                }
            }
            sel(&items, &p, "")
        }

        StepKind::DuplicateColumn { column, new_column } => {
            chain.require(column)?;
            check_user_name(new_column)?;
            let mut all = vis.clone();
            all.push(new_column.clone());
            check_unique_ci(&all)?;
            let mut items = chain.passthrough();
            items.push(format!("{} AS {}", qi(column), qi(new_column)));
            if chain.has_flag(column) {
                items.push(format!("{} AS {}", qi(&flag_name(column)), qi(&flag_name(new_column))));
            }
            sel(&items, &p, "")
        }

        StepKind::ReorderColumns { columns } => {
            check_unique_ci(columns)?;
            if columns.len() != vis.len() || !columns.iter().all(|c| vis.contains(c)) {
                return Err("reorderColumns deve listar exatamente as colunas existentes, sem repetir nem omitir".into());
            }
            let mut items = vec![qi(ROW_IDX)];
            for c in columns {
                items.push(qi(c));
                if chain.has_flag(c) {
                    items.push(qi(&flag_name(c)));
                }
            }
            sel(&items, &p, "")
        }

        StepKind::AddIndexColumn { new_column, start, step } => {
            check_user_name(new_column)?;
            let mut all = vis.clone();
            all.push(new_column.clone());
            check_unique_ci(&all)?;
            let mut items = chain.passthrough();
            items.push(format!(
                "(CAST({} AS BIGINT) + CAST({} AS BIGINT) * (row_number() OVER (ORDER BY {}) - 1)) AS {}",
                start,
                step,
                qi(ROW_IDX),
                qi(new_column)
            ));
            sel(&items, &p, "")
        }

        StepKind::AddConditionalColumn {
            new_column,
            rules,
            otherwise,
            ty,
        } => {
            check_user_name(new_column)?;
            let mut all = vis.clone();
            all.push(new_column.clone());
            check_unique_ci(&all)?;
            if rules.is_empty() {
                return Err("coluna condicional sem regras".into());
            }
            let mut branches = Vec::new();
            for r in rules {
                branches.push((Some(cond_sql(chain, &r.when)?), value_or_column_sql(chain, &r.then)?));
            }
            branches.push((None, value_or_column_sql(chain, otherwise)?));
            let cats: Vec<Cat> = branches.iter().map(|(_, (_, c))| *c).filter(|c| *c != Cat::Null).collect();
            let mixed = cats.windows(2).any(|w| !cats_compatible(w[0], w[1]) || (w[0] == Cat::Text) != (w[1] == Cat::Text));
            let mut case = String::from("CASE");
            let mut else_part = String::new();
            for (cond, (v, c)) in &branches {
                let v = if mixed && *c != Cat::Text && *c != Cat::Null {
                    to_text(v, *c, INVARIANT)
                } else {
                    v.clone()
                };
                match cond {
                    Some(cs) => case.push_str(&format!(" WHEN COALESCE({}, FALSE) THEN {}", cs, v)),
                    None => else_part = format!(" ELSE {} END", v),
                }
            }
            case.push_str(&else_part);
            let result_cat = if mixed { Cat::Text } else { cats.first().copied().unwrap_or(Cat::Null) };
            let expr = match ty {
                Some(t) => convert_expr(&format!("({})", case), result_cat, *t, INVARIANT, false),
                None => case,
            };
            let mut items = chain.passthrough();
            items.push(format!("{} AS {}", expr, qi(new_column)));
            sel(&items, &p, "")
        }

        StepKind::AddCustomColumn {
            new_column,
            expression,
            ty,
        } => {
            check_user_name(new_column)?;
            let mut all = vis.clone();
            all.push(new_column.clone());
            check_unique_ci(&all)?;
            let (expr, cat) = custom_expr::translate(expression, chain)?;
            let expr = match ty {
                Some(t) => convert_expr(&format!("({})", expr), cat, *t, INVARIANT, false),
                None => expr,
            };
            let mut items = chain.passthrough();
            items.push(format!("{} AS {}", expr, qi(new_column)));
            sel(&items, &p, "")
        }

        StepKind::TransformColumns { columns, expression, ty } => {
            if columns.is_empty() {
                return Err("transformColumns exige ao menos uma coluna".into());
            }
            for c in columns {
                chain.require(c)?;
            }
            let mut items = vec![qi(ROW_IDX)];
            let mut new_flags: Vec<String> = Vec::new();
            for c in chain.visible() {
                if !columns.contains(&c.name) {
                    items.push(qi(&c.name));
                    continue;
                }
                let cat = cat_of(&c.ty);
                let x = qi(&c.name);
                let (expr, rescat) = custom_expr::translate_cell(expression, chain, (x.clone(), cat))
                    .map_err(|e| format!("'{}': {}", c.name, e))?;
                let conv = match ty {
                    Some(t) => convert_expr(&format!("({})", expr), rescat, *t, INVARIANT, false),
                    None => expr,
                };
                items.push(format!("{} AS {}", conv, x));
                let failed = conversion_failed(&x, cat, &conv);
                let old = if chain.has_flag(&c.name) {
                    format!("COALESCE({}, FALSE)", qi(&flag_name(&c.name)))
                } else {
                    "FALSE".to_string()
                };
                new_flags.push(format!("({} OR {}) AS {}", old, failed, qi(&flag_name(&c.name))));
            }
            for f in chain.flags() {
                let col = &f[ERR_PREFIX.len()..];
                if !columns.iter().any(|c| c == col) {
                    items.push(qi(&f));
                }
            }
            items.extend(new_flags);
            sel(&items, &p, "")
        }

        StepKind::SplitColumn {
            column,
            mode,
            delimiter,
            positions,
            length,
            into,
        } => {
            let info = chain.require(column)?;
            if into.is_empty() {
                return Err("a divisão precisa de ao menos uma coluna de saída".into());
            }
            for n in into {
                check_user_name(n)?;
            }
            let mut final_names: Vec<String> = Vec::new();
            for n in &vis {
                if n == column {
                    final_names.extend(into.iter().cloned());
                } else {
                    final_names.push(n.clone());
                }
            }
            check_unique_ci(&final_names)?;
            let s = to_text(&qi(column), cat_of(&info.ty), INVARIANT);
            let parts: Vec<String> = match mode {
                SplitMode::DelimiterEach | SplitMode::DelimiterLeftmost | SplitMode::DelimiterRightmost => {
                    let d = delimiter.as_deref().unwrap_or("");
                    if d.is_empty() {
                        return Err("delimitador vazio".into());
                    }
                    let dl = lit_str(d);
                    match mode {
                        SplitMode::DelimiterEach => (1..=into.len())
                            .map(|i| format!("string_split({}, {})[{}]", s, dl, i))
                            .collect(),
                        SplitMode::DelimiterLeftmost => {
                            let pos = format!("strpos({}, {})", s, dl);
                            let mut v = vec![format!(
                                "(CASE WHEN {pos} > 0 THEN substr({s}, 1, {pos} - 1) ELSE {s} END)",
                                pos = pos,
                                s = s
                            )];
                            if into.len() > 1 {
                                v.push(format!(
                                    "(CASE WHEN {pos} > 0 THEN substr({s}, {pos} + length({d})) END)",
                                    pos = pos,
                                    s = s,
                                    d = dl
                                ));
                            }
                            v.extend((2..into.len()).map(|_| "CAST(NULL AS VARCHAR)".to_string()));
                            v
                        }
                        _ => {
                            // position of the last occurrence (1-based), 0 when absent
                            let rpos = format!(
                                "(CASE WHEN strpos(reverse({s}), reverse({d})) > 0 THEN length({s}) - strpos(reverse({s}), reverse({d})) - length({d}) + 2 ELSE 0 END)",
                                s = s,
                                d = dl
                            );
                            let mut v = vec![format!(
                                "(CASE WHEN {r} > 0 THEN substr({s}, 1, {r} - 1) ELSE {s} END)",
                                r = rpos,
                                s = s
                            )];
                            if into.len() > 1 {
                                v.push(format!(
                                    "(CASE WHEN {r} > 0 THEN substr({s}, {r} + length({d})) END)",
                                    r = rpos,
                                    s = s,
                                    d = dl
                                ));
                            }
                            v.extend((2..into.len()).map(|_| "CAST(NULL AS VARCHAR)".to_string()));
                            v
                        }
                    }
                }
                SplitMode::Positions => {
                    let pos = positions.clone().unwrap_or_default();
                    if pos.is_empty() {
                        return Err("posições de divisão vazias".into());
                    }
                    (0..into.len())
                        .map(|i| match pos.get(i) {
                            None => "CAST(NULL AS VARCHAR)".to_string(),
                            Some(&start) => {
                                let len = pos.get(i + 1).map(|&e| e.saturating_sub(start));
                                let sub = match len {
                                    Some(l) => format!("substr({}, {}, {})", s, start + 1, l),
                                    None => format!("substr({}, {})", s, start + 1),
                                };
                                if start == 0 {
                                    sub
                                } else {
                                    format!("(CASE WHEN length({}) > {} THEN {} END)", s, start, sub)
                                }
                            }
                        })
                        .collect()
                }
                SplitMode::FixedLength => {
                    let l = length.unwrap_or(0);
                    if l == 0 {
                        return Err("comprimento de divisão deve ser maior que zero".into());
                    }
                    (0..into.len() as u64)
                        .map(|i| {
                            let start = i * l;
                            if start == 0 {
                                format!("substr({}, 1, {})", s, l)
                            } else {
                                format!(
                                    "(CASE WHEN length({}) > {} THEN substr({}, {}, {}) END)",
                                    s,
                                    start,
                                    s,
                                    start + 1,
                                    l
                                )
                            }
                        })
                        .collect()
                }
            };
            let mut items = vec![qi(ROW_IDX)];
            for n in &vis {
                if n == column {
                    for (expr, name) in parts.iter().zip(into) {
                        items.push(format!("{} AS {}", expr, qi(name)));
                    }
                } else {
                    items.push(qi(n));
                }
            }
            items.extend(
                chain
                    .flags()
                    .iter()
                    .filter(|f| **f != flag_name(column))
                    .map(|f| qi(f)),
            );
            sel(&items, &p, "")
        }

        StepKind::MergeColumns {
            columns,
            separator,
            new_column,
        } => {
            if columns.is_empty() {
                return Err("nenhuma coluna para mesclar".into());
            }
            check_user_name(new_column)?;
            let mut texts = Vec::new();
            for c in columns {
                let info = chain.require(c)?;
                texts.push(format!("COALESCE({}, '')", to_text(&qi(c), cat_of(&info.ty), INVARIANT)));
            }
            let merged = texts.join(&format!(" || {} || ", lit_str(separator)));
            let first_pos = vis.iter().position(|n| columns.contains(n)).unwrap_or(0);
            let mut final_names = Vec::new();
            let mut items = vec![qi(ROW_IDX)];
            for (i, n) in vis.iter().enumerate() {
                if i == first_pos {
                    items.push(format!("({}) AS {}", merged, qi(new_column)));
                    final_names.push(new_column.clone());
                }
                if !columns.contains(n) {
                    items.push(qi(n));
                    final_names.push(n.clone());
                }
            }
            check_unique_ci(&final_names)?;
            let src_flags: Vec<String> = columns
                .iter()
                .filter(|c| chain.has_flag(c))
                .map(|c| format!("COALESCE({}, FALSE)", qi(&flag_name(c))))
                .collect();
            for f in chain.flags() {
                let col = &f[ERR_PREFIX.len()..];
                if !columns.iter().any(|c| c == col) && col != new_column {
                    items.push(qi(&f));
                }
            }
            if !src_flags.is_empty() {
                items.push(format!("({}) AS {}", src_flags.join(" OR "), qi(&flag_name(new_column))));
            }
            sel(&items, &p, "")
        }

        _ => unreachable!("compile_columns_step: step kind nao pertence a esta familia"),
    })
}
