// v0.12 Rodada 3, Frente G: dividido de `etl/sql.rs` (refatoracao pura; so moveu codigo).

use super::*;

pub(super) fn compile_types_step(ctx: &mut CompileCtx<'_>, chain: &Chain, p: String, _vis: Vec<String>, kind: &StepKind) -> Result<String, String> {
    Ok(match kind {
        StepKind::ChangeType { columns, culture } => {
            let cul = match culture_info(culture.as_deref()) {
                Ok(c) => c,
                Err(e) => {
                    ctx.warnings.push(format!("{}; usando cultura invariante", e));
                    INVARIANT
                }
            };
            let mut seen = HashSet::new();
            for spec in columns {
                chain.require(&spec.column)?;
                if !seen.insert(spec.column.clone()) {
                    return Err(format!("coluna '{}' repetida na alteração de tipo", spec.column));
                }
            }
            let mut items = vec![qi(ROW_IDX)];
            let mut new_flags: Vec<String> = Vec::new();
            for c in chain.visible() {
                match columns.iter().find(|s| s.column == c.name) {
                    Some(spec) => {
                        let cat = cat_of(&c.ty);
                        let x = qi(&c.name);
                        let conv = convert_expr(&x, cat, spec.ty, cul, ctx.typed_text);
                        items.push(format!("{} AS {}", conv, x));
                        let failed = if spec.ty == EtlType::Text {
                            "FALSE".to_string()
                        } else {
                            conversion_failed(&x, cat, &conv)
                        };
                        let old = if chain.has_flag(&c.name) {
                            format!("COALESCE({}, FALSE)", qi(&flag_name(&c.name)))
                        } else {
                            "FALSE".to_string()
                        };
                        new_flags.push(format!("({} OR {}) AS {}", old, failed, qi(&flag_name(&c.name))));
                    }
                    None => items.push(qi(&c.name)),
                }
            }
            for f in chain.flags() {
                let col = &f[ERR_PREFIX.len()..];
                if !columns.iter().any(|s| s.column == col) {
                    items.push(qi(&f));
                }
            }
            items.extend(new_flags);
            sel(&items, &p, "")
        }

        _ => unreachable!("compile_types_step: step kind nao pertence a esta familia"),
    })
}
