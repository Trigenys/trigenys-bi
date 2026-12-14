// v0.12 Rodada 3, Frente G: dividido de `etl/sql.rs` (refatoracao pura; so moveu codigo).

use super::*;

pub(super) fn compile_combine_step(ctx: &mut CompileCtx<'_>, chain: &Chain, p: String, vis: Vec<String>, kind: &StepKind) -> Result<String, String> {
    Ok(match kind {
        StepKind::MergeQueries {
            right_query,
            left_keys,
            right_keys,
            join_kind,
            expand,
        } => {
            if left_keys.len() != right_keys.len() || left_keys.is_empty() {
                return Err("chaves de mesclagem inválidas".into());
            }
            let right_schema = describe(ctx.conn, &format!("SELECT * FROM {}", qi(right_query))).map_err(|e| {
                format!("A consulta '{}' ainda não foi carregada no modelo: {}", right_query, e)
            })?;
            let rhas = |n: &str| right_schema.iter().any(|c| c.name == n);
            for k in left_keys {
                chain.require(k)?;
            }
            for k in right_keys {
                if !rhas(k) {
                    return Err(format!("A coluna '{}' não existe em '{}'.", k, right_query));
                }
            }
            let mut final_names = vis.clone();
            for e in expand {
                if !rhas(&e.column) {
                    return Err(format!("A coluna '{}' não existe em '{}'.", e.column, right_query));
                }
                check_user_name(&e.as_name)?;
                final_names.push(e.as_name.clone());
            }
            check_unique_ci(&final_names)?;
            let on: Vec<String> = left_keys
                .iter()
                .zip(right_keys)
                .map(|(l, r)| format!("__l.{} IS NOT DISTINCT FROM __r.{}", qi(l), qi(r)))
                .collect();
            let (join, filter) = match join_kind {
                JoinKind::LeftOuter => ("LEFT JOIN", String::new()),
                JoinKind::Inner => ("INNER JOIN", String::new()),
                JoinKind::RightOuter => ("RIGHT JOIN", String::new()),
                JoinKind::FullOuter => ("FULL OUTER JOIN", String::new()),
                JoinKind::LeftAnti => ("LEFT JOIN", "WHERE __r.\"__rid\" IS NULL".to_string()),
                JoinKind::RightAnti => ("RIGHT JOIN", format!("WHERE __l.{} IS NULL", qi(ROW_IDX))),
            };
            let mut items = vec![format!(
                "row_number() OVER (ORDER BY __l.{} NULLS LAST, __r.\"__rid\") AS {}",
                qi(ROW_IDX),
                qi(ROW_IDX)
            )];
            for c in chain.schema.iter().filter(|c| c.name != ROW_IDX) {
                items.push(format!("__l.{}", qi(&c.name)));
            }
            for e in expand {
                items.push(format!("__r.{} AS {}", qi(&e.column), qi(&e.as_name)));
            }
            format!(
                "SELECT {} FROM {} AS __l {} (SELECT rowid AS \"__rid\", * FROM {}) AS __r ON {} {}",
                items.join(", "),
                p,
                join,
                qi(right_query),
                on.join(" AND "),
                filter
            )
        }

        StepKind::AppendQueries { queries } => {
            if queries.is_empty() {
                return Ok(sel(&chain.passthrough(), &p, ""));
            }
            let mut parts = vec![format!(
                "SELECT {}, 0 AS \"__src\", {} AS \"__ord\" FROM {}",
                if vis.is_empty() { "NULL AS \"__empty\"".to_string() } else { vis.iter().map(|n| qi(n)).collect::<Vec<_>>().join(", ") },
                qi(ROW_IDX),
                p
            )];
            for (i, q) in queries.iter().enumerate() {
                let rs = describe(ctx.conn, &format!("SELECT * FROM {}", qi(q)))
                    .map_err(|e| format!("A consulta '{}' ainda não foi carregada no modelo: {}", q, e))?;
                for c in &rs {
                    check_user_name(&c.name)?;
                }
                parts.push(format!(
                    "SELECT *, {} AS \"__src\", rowid AS \"__ord\" FROM {}",
                    i + 1,
                    qi(q)
                ));
            }
            let exclude = if vis.is_empty() {
                "\"__src\", \"__ord\", \"__empty\""
            } else {
                "\"__src\", \"__ord\""
            };
            format!(
                "SELECT row_number() OVER (ORDER BY \"__src\", \"__ord\") AS {}, * EXCLUDE ({}) FROM ({}) AS __u",
                qi(ROW_IDX),
                exclude,
                parts.join(" UNION ALL BY NAME ")
            )
        }

        _ => unreachable!("compile_combine_step: step kind nao pertence a esta familia"),
    })
}
