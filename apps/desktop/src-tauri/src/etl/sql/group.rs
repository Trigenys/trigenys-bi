// v0.12 Rodada 3, Frente G: dividido de `etl/sql.rs` (refatoracao pura; so moveu codigo).

use super::*;

pub(super) fn compile_group_step(_ctx: &mut CompileCtx<'_>, chain: &Chain, p: String, vis: Vec<String>, kind: &StepKind) -> Result<String, String> {
    Ok(match kind {
        StepKind::GroupBy { keys, aggregations } => {
            for k in keys {
                chain.require(k)?;
            }
            let mut names = keys.clone();
            let mut items = vec![format!("min({}) AS {}", qi(ROW_IDX), qi(ROW_IDX))];
            items.extend(keys.iter().map(|k| qi(k)));
            for a in aggregations {
                check_user_name(&a.name)?;
                if let Some(c) = &a.column {
                    chain.require(c)?;
                }
                names.push(a.name.clone());
                items.push(format!("{} AS {}", agg_sql(a.op, a.column.as_deref(), "", &vis)?, qi(&a.name)));
            }
            check_unique_ci(&names)?;
            let group = if keys.is_empty() {
                String::new()
            } else {
                format!("GROUP BY {}", keys.iter().map(|k| qi(k)).collect::<Vec<_>>().join(", "))
            };
            sel(&items, &p, &group)
        }

        _ => unreachable!("compile_group_step: step kind nao pertence a esta familia"),
    })
}
