use crate::pbi::{
    map_tmsl_datatype, PbiCalculationGroupMeta, PbiCalculationItemMeta, PbiColumnMeta,
    PbiFunctionMeta, PbiMeasureMeta, PbiPartitionMeta, PbiRelationshipMeta, PbiRoleMeta,
    PbiRoleTablePermissionMeta, PbiTableMeta,
};

/// Parses a TMDL table file (`definition/tables/*.tmdl`).
pub fn parse_table_tmdl(content: &str) -> Result<PbiTableMeta, String> {
    let lines: Vec<&str> = content.lines().collect();
    let mut table_name = String::new();
    let mut is_hidden = false;
    let mut is_calculated_table = false;
    let mut columns = Vec::new();
    let mut measures = Vec::new();
    let mut partitions = Vec::new();
    let mut calc_group_precedence: i32 = 0;
    let mut calc_group_seen = false;
    let mut calc_items: Vec<PbiCalculationItemMeta> = Vec::new();

    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("///") {
            i += 1;
            continue;
        }

        let indent = leading_indent(line);

        if indent == 0 && trimmed.starts_with("table ") {
            let rest = trimmed.trim_start_matches("table ").trim();
            table_name = unquote_tmdl_name(rest);
            i += 1;
            continue;
        }

        if trimmed == "isHidden" && indent <= 1 {
            is_hidden = true;
            i += 1;
            continue;
        }

        if trimmed == "calculationGroup" {
            calc_group_seen = true;
            let cg_indent = indent;
            i += 1;
            while i < lines.len() {
                let sub = lines[i];
                let sub_trim = sub.trim();
                if sub_trim.is_empty() {
                    i += 1;
                    continue;
                }
                if leading_indent(sub) <= cg_indent {
                    break;
                }
                // Power BI nests calculation items inside calculationGroup;
                // return to the outer parser rather than consume them.
                if sub_trim.starts_with("calculationItem ") {
                    break;
                }
                if let Some(p) = sub_trim.strip_prefix("precedence:") {
                    calc_group_precedence = p.trim().parse().unwrap_or(0);
                }
                i += 1;
            }
            continue;
        }

        if let Some(after_item) = trimmed.strip_prefix("calculationItem ") {
            let ci_indent = indent;
            let (raw_name, inline_expr) = split_tmdl_assignment(after_item);
            let name = unquote_tmdl_name(raw_name);
            let mut expr_lines: Vec<String> = Vec::new();
            let mut in_code_fence = false;
            let mut fsd_lines: Vec<String> = Vec::new();
            let mut in_fsd = false;
            let mut in_fsd_fence = false;

            if let Some(first) = inline_expr {
                let ftrim = first.trim();
                if ftrim == "```" {
                    in_code_fence = true;
                } else if !ftrim.is_empty() {
                    expr_lines.push(ftrim.to_string());
                }
            }

            let mut ordinal: i32 = 0;

            i += 1;
            while i < lines.len() {
                let sub = lines[i];
                let sub_trim = sub.trim();
                if sub_trim.is_empty() {
                    if in_code_fence || in_fsd_fence {
                        if in_fsd {
                            fsd_lines.push(String::new());
                        } else {
                            expr_lines.push(String::new());
                        }
                    }
                    i += 1;
                    continue;
                }
                let sub_indent = leading_indent(sub);
                if sub_indent <= ci_indent && !in_code_fence && !in_fsd_fence {
                    break;
                }

                if in_code_fence {
                    if sub_trim == "```" {
                        in_code_fence = false;
                    } else {
                        expr_lines.push(sub_trim.to_string());
                    }
                    i += 1;
                    continue;
                }
                if in_fsd_fence {
                    if sub_trim == "```" {
                        in_fsd_fence = false;
                    } else {
                        fsd_lines.push(sub_trim.to_string());
                    }
                    i += 1;
                    continue;
                }

                if sub_indent <= ci_indent {
                    break;
                }

                if let Some(o) = sub_trim.strip_prefix("ordinal:") {
                    ordinal = o.trim().parse().unwrap_or(0);
                } else if let Some(fsd_rest) = sub_trim.strip_prefix("formatStringDefinition =") {
                    in_fsd = true;
                    let r = fsd_rest.trim();
                    if r == "```" {
                        in_fsd_fence = true;
                    } else if !r.is_empty() {
                        fsd_lines.push(r.to_string());
                    }
                } else if sub_trim.starts_with("lineageTag:") || sub_trim.starts_with("annotation ") {
                    // metadata property
                } else if sub_trim == "```" {
                    if in_fsd {
                        in_fsd_fence = true;
                    } else {
                        in_code_fence = true;
                    }
                } else if !sub_trim.contains(':') || expr_lines.is_empty() || sub_indent >= ci_indent + 2 {
                    if in_fsd {
                        fsd_lines.push(sub_trim.to_string());
                    } else {
                        expr_lines.push(sub_trim.to_string());
                    }
                }
                i += 1;
            }

            calc_items.push(PbiCalculationItemMeta {
                name,
                expression: expr_lines.join("\n").trim().to_string(),
                ordinal,
                format_string_expression: if fsd_lines.is_empty() {
                    None
                } else {
                    Some(fsd_lines.join("\n").trim().to_string())
                },
            });
            continue;
        }

        if let Some(after_col) = trimmed.strip_prefix("column ") {
            let col_indent = indent;
            let (raw_name, inline_expr) = split_tmdl_assignment(after_col);
            let name = unquote_tmdl_name(raw_name);
            let mut data_type = "text".to_string();
            let mut format_string = None;
            let mut sort_by_column = None;
            let mut col_hidden = false;
            let mut expression = inline_expr;
            let mut continuation=Vec::new();
            let mut fenced=expression.as_deref()==Some("```");
            if fenced{expression=Some(String::new());}
            let mut metadata=false;

            i += 1;
            while i < lines.len() {
                let sub = lines[i];
                let sub_trim = sub.trim();
                if sub_trim.is_empty() {
                    i += 1;
                    continue;
                }
                let sub_indent = leading_indent(sub);
                if sub_indent <= col_indent && !fenced { break; }
                if fenced {
                    if sub_trim=="```"{fenced=false;}else{continuation.push(sub_trim.to_string());}
                    i+=1;continue;
                }
                if sub_trim=="```" && expression.is_some() && !metadata {
                    fenced=true;i+=1;continue;
                }
                // Properties begin at the metadata indentation; subsequent
                // annotation children must never become part of the DAX body.
                if ["dataType:","formatString:","sortByColumn:","sourceColumn:","lineageTag:","sourceLineageTag:","summarizeBy:","dataCategory:","annotation ","changedProperty ","extendedProperty "].iter().any(|prefix|sub_trim.starts_with(prefix))
                    || matches!(sub_trim,"isHidden"|"isKey"|"isNameInferred"|"isDataTypeInferred"|"isNullable"|"isUnique") {metadata=true;}
                if let Some(dt) = sub_trim.strip_prefix("dataType:") {
                    data_type = map_tmsl_datatype(dt).to_string();
                } else if let Some(fs) = sub_trim.strip_prefix("formatString:") {
                    format_string = Some(fs.trim().trim_matches('"').to_string());
                } else if let Some(sbc) = sub_trim.strip_prefix("sortByColumn:") {
                    sort_by_column = Some(unquote_tmdl_name(sbc.trim()));
                } else if sub_trim == "isHidden" {
                    col_hidden = true;
                } else if let Some(expr_rest) = sub_trim.strip_prefix("expression:") {
                    expression = Some(expr_rest.trim().to_string());
                } else if expression.is_some() && !metadata {
                    continuation.push(sub_trim.to_string());
                }
                i += 1;
            }

            if fenced{return Err(format!("Unclosed calculated column expression: {name}"));}
            if let Some(expr)=expression.as_mut(){
                if !continuation.is_empty(){if !expr.is_empty(){expr.push('\n');}expr.push_str(&continuation.join("\n"));}
            }
            let is_calc = expression.is_some();
            columns.push(PbiColumnMeta {
                name,
                data_type,
                format_string,
                sort_by_column,
                is_hidden: col_hidden,
                is_calculated: is_calc,
                expression,
            });
            continue;
        }

        if let Some(after_measure) = trimmed.strip_prefix("measure ") {
            let m_indent = indent;
            let (raw_name, inline_expr) = split_tmdl_assignment(after_measure);
            let name = unquote_tmdl_name(raw_name);
            let mut expr_lines: Vec<String> = Vec::new();
            let mut in_code_fence = false;

            if let Some(first) = inline_expr {
                let ftrim = first.trim();
                if ftrim == "```" {
                    in_code_fence = true;
                } else if !ftrim.is_empty() {
                    expr_lines.push(ftrim.to_string());
                }
            }

            let mut format_string = None;
            let mut display_folder = None;
            let mut description = None;
            let mut metadata_indent: Option<usize> = None;

            i += 1;
            while i < lines.len() {
                let sub = lines[i];
                let sub_trim = sub.trim();
                if in_code_fence {
                    if sub_trim == "```" {
                        in_code_fence = false;
                    } else {
                        expr_lines.push(sub_trim.to_string());
                    }
                    i += 1;
                    continue;
                }

                if sub_trim.is_empty() {
                    i += 1;
                    continue;
                }

                let sub_indent = leading_indent(sub);
                if sub_indent <= m_indent {
                    break;
                }
                // Metadata expressions (dynamic formats, detail rows, KPI)
                // are not part of the numeric DAX expression.
                if let Some(depth) = metadata_indent {
                    if sub_indent > depth { i += 1; continue; }
                    metadata_indent = None;
                }

                if let Some(fs) = sub_trim.strip_prefix("formatString:") {
                    format_string = Some(fs.trim().trim_matches('"').to_string());
                } else if let Some(df) = sub_trim.strip_prefix("displayFolder:") {
                    display_folder = Some(df.trim().trim_matches('"').to_string());
                } else if let Some(desc) = sub_trim.strip_prefix("description:") {
                    description = Some(desc.trim().trim_matches('"').to_string());
                } else if sub_trim == "isHidden"
                    || sub_trim == "isSimpleMeasure"
                    || sub_trim.starts_with("lineageTag:")
                    || sub_trim.starts_with("sourceLineageTag:")
                    || sub_trim.starts_with("annotation ")
                    || sub_trim.starts_with("changedProperty ")
                    || sub_trim.starts_with("formatStringDefinition")
                    || sub_trim.starts_with("detailRowsDefinition")
                    || sub_trim == "kpi"
                    || sub_trim.starts_with("extendedProperty ")
                {
                    metadata_indent = Some(sub_indent);
                } else if sub_trim == "```" {
                    in_code_fence = true;
                } else if !sub_trim.contains(':') || expr_lines.is_empty() || sub_indent >= m_indent + 2 {
                    expr_lines.push(sub_trim.to_string());
                }
                i += 1;
            }

            measures.push(PbiMeasureMeta {
                name,
                table_name: table_name.clone(),
                expression: expr_lines.join("\n").trim().to_string(),
                format_string,
                display_folder,
                description,
            });
            continue;
        }

        if let Some(after_part) = trimmed.strip_prefix("partition ") {
            let p_indent = indent;
            let (raw_name, rhs) = split_tmdl_assignment(after_part);
            let name = unquote_tmdl_name(raw_name);
            let source_type = rhs.unwrap_or_else(|| "m".to_string()).trim().to_string();
            if source_type.eq_ignore_ascii_case("calculated") {
                is_calculated_table = true;
            }

            let mut mode = "import".to_string();
            let mut expr_lines = Vec::new();
            let mut reading_source = false;

            i += 1;
            while i < lines.len() {
                let sub = lines[i];
                let sub_trim = sub.trim();
                if sub_trim.is_empty() {
                    if reading_source {
                        expr_lines.push(String::new());
                    }
                    i += 1;
                    continue;
                }
                let sub_indent = leading_indent(sub);
                if sub_indent <= p_indent {
                    break;
                }

                if let Some(m) = sub_trim.strip_prefix("mode:") {
                    mode = m.trim().to_string();
                    reading_source = false;
                } else if let Some(src_rest) = sub_trim.strip_prefix("source =") {
                    reading_source = true;
                    let r = src_rest.trim();
                    if !r.is_empty() && r != "```" {
                        expr_lines.push(r.to_string());
                    }
                } else if sub_trim.starts_with("annotation ") {
                    reading_source = false;
                } else if reading_source && sub_trim != "```" {
                    expr_lines.push(sub_trim.to_string());
                }
                i += 1;
            }

            partitions.push(PbiPartitionMeta {
                name,
                mode,
                source_type,
                expression: expr_lines.join("\n").trim().to_string(),
            });
            continue;
        }

        i += 1;
    }

    if table_name.is_empty() {
        return Err("Arquivo TMDL sem declaração 'table'.".to_string());
    }

    // Ensure measure table_name is populated even if table declaration was parsed cleanly
    for m in &mut measures {
        if m.table_name.is_empty() {
            m.table_name = table_name.clone();
        }
    }

    Ok(PbiTableMeta {
        name: table_name,
        columns,
        measures,
        partitions,
        is_calculated: is_calculated_table,
        is_hidden,
        calculation_group: if calc_group_seen {
            Some(PbiCalculationGroupMeta {
                precedence: calc_group_precedence,
                items: calc_items,
            })
        } else {
            None
        },
    })
}

/// Parses `definition/relationships.tmdl`.
pub fn parse_relationships_tmdl(content: &str) -> Vec<PbiRelationshipMeta> {
    let lines: Vec<&str> = content.lines().collect();
    let mut out = Vec::new();
    let mut i = 0;

    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();
        if trimmed.starts_with("relationship ") {
            let rel_indent = leading_indent(line);
            let mut from_table = String::new();
            let mut from_column = String::new();
            let mut to_table = String::new();
            let mut to_column = String::new();
            let mut cross = "single".to_string();
            let mut security=None;
            let mut is_active = true;
            let mut from_card = "many";
            let mut to_card = "one";

            i += 1;
            while i < lines.len() {
                let sub = lines[i];
                let sub_trim = sub.trim();
                if sub_trim.is_empty() {
                    i += 1;
                    continue;
                }
                if leading_indent(sub) <= rel_indent {
                    break;
                }
                if let Some(v) = sub_trim.strip_prefix("fromColumn:") {
                    let (t, c) = parse_tmdl_column_ref(v.trim());
                    from_table = t;
                    from_column = c;
                } else if let Some(v) = sub_trim.strip_prefix("toColumn:") {
                    let (t, c) = parse_tmdl_column_ref(v.trim());
                    to_table = t;
                    to_column = c;
                } else if let Some(v) = sub_trim.strip_prefix("crossFilteringBehavior:") {
                    if v.trim().eq_ignore_ascii_case("bothDirections") {
                        cross = "both".to_string();
                    }
                } else if let Some(v)=sub_trim.strip_prefix("securityFilteringBehavior:") {
                    security=Some(super::normalize_security_direction(v));
                } else if let Some(v) = sub_trim.strip_prefix("isActive:") {
                    is_active = !v.trim().eq_ignore_ascii_case("false");
                } else if let Some(v) = sub_trim.strip_prefix("fromCardinality:") {
                    from_card = if v.trim().eq_ignore_ascii_case("one") { "one" } else { "many" };
                } else if let Some(v) = sub_trim.strip_prefix("toCardinality:") {
                    to_card = if v.trim().eq_ignore_ascii_case("many") { "many" } else { "one" };
                }
                i += 1;
            }

            if !from_table.is_empty() && !to_table.is_empty() {
                let cardinality = match (from_card, to_card) {
                    ("one", "one") => "1:1",
                    ("one", "many") => "1:N",
                    ("many", "many") => "N:N",
                    _ => "N:1",
                }
                .to_string();

                out.push(PbiRelationshipMeta {
                    from_table,
                    from_column,
                    to_table,
                    to_column,
                    cardinality,
                    cross_filter_direction: cross,
                    security_filter_direction:security,
                    is_active,
                });
            }
            continue;
        }
        i += 1;
    }

    out
}

/// v0.12 Frente A2 (RLS): parses `definition/roles/<Nome>.tmdl`.
/// Standard Power BI TMDL grammar:
/// ```text
/// role 'Nome do Papel'
///     modelPermission: read
///     tablePermission 'Tabela' = [Coluna] = "Valor"
/// ```
pub fn parse_role_tmdl(content: &str) -> Option<PbiRoleMeta> {
    let lines: Vec<&str> = content.lines().collect();
    let mut role_name = String::new();
    let mut model_permission = "read".to_string();
    let mut table_permissions = Vec::new();
    let mut i = 0;

    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("///") {
            i += 1;
            continue;
        }
        let indent = leading_indent(line);

        if indent == 0 && trimmed.starts_with("role ") {
            let rest = trimmed.trim_start_matches("role ").trim();
            role_name = unquote_tmdl_name(rest);
            i += 1;
            continue;
        }

        if let Some(p) = trimmed.strip_prefix("modelPermission:") {
            model_permission = p.trim().to_string();
            i += 1;
            continue;
        }

        if let Some(after) = trimmed.strip_prefix("tablePermission ") {
            let (raw_name, rhs) = split_tmdl_assignment(after);
            let table = unquote_tmdl_name(raw_name);
            let filter_expression = rhs.unwrap_or_default().trim().to_string();
            if !table.is_empty() && !filter_expression.is_empty() {
                table_permissions.push(PbiRoleTablePermissionMeta { table, filter_expression });
            }
            i += 1;
            continue;
        }

        i += 1;
    }

    if role_name.is_empty() {
        return None;
    }
    Some(PbiRoleMeta { name: role_name, model_permission, table_permissions })
}

/// v0.13 Frente B: parses `definition/functions.tmdl` (UDF library
/// round-trip). File naming is a conservative choice: Microsoft's own docs
/// for the DAX UDF TMDL grammar (`function 'Nome' = (...) => ...`) don't
/// pin down a required file name, so this mirrors the one-file-per-concern
/// convention already used for `relationships.tmdl` (see `docs/V013.md`
/// Frente B report for the write-up).
///
/// Grammar, one function per top-level `function` line:
/// ```text
/// function 'Nome' = (x: SCALAR VAL, t: TABLE) =>
///     <body, possibly spanning further indented lines>
/// ```
/// (an inline one-line body right after `=>` on the same line is also
/// accepted). Each entry is handed as raw text to
/// `dax::udf::parse_udf_definition`, which is the single source of truth
/// for whether it is actually a valid UDF — this parser only locates the
/// three raw strings (name/params/body).
pub fn parse_functions_tmdl(content: &str) -> Vec<PbiFunctionMeta> {
    let lines: Vec<&str> = content.lines().collect();
    let mut functions = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("///") {
            i += 1;
            continue;
        }
        let indent = leading_indent(line);
        if indent == 0 && trimmed.starts_with("function ") {
            let f_indent = indent;
            let after = trimmed.trim_start_matches("function ").trim();
            let (raw_name, rhs) = split_tmdl_assignment(after);
            let name = unquote_tmdl_name(raw_name);
            let rhs = rhs.unwrap_or_default();
            let (params, inline_body) = match rhs.find("=>") {
                Some(idx) => (
                    rhs[..idx].trim().to_string(),
                    Some(rhs[idx + 2..].trim().to_string()),
                ),
                None => (rhs.trim().to_string(), None),
            };

            let mut body_lines: Vec<String> = Vec::new();
            if let Some(b) = inline_body {
                if !b.is_empty() {
                    body_lines.push(b);
                }
            }

            i += 1;
            while i < lines.len() {
                let sub = lines[i];
                let sub_trim = sub.trim();
                if sub_trim.is_empty() {
                    i += 1;
                    continue;
                }
                if leading_indent(sub) <= f_indent {
                    break;
                }
                body_lines.push(sub_trim.to_string());
                i += 1;
            }

            functions.push(PbiFunctionMeta {
                name,
                params,
                body: body_lines.join("\n").trim().to_string(),
            });
            continue;
        }
        i += 1;
    }
    functions
}

fn leading_indent(line: &str) -> usize {
    line.chars().take_while(|c| *c == '\t' || *c == ' ').count()
}

fn unquote_tmdl_name(raw: &str) -> String {
    let t = raw.trim();
    if t.starts_with('\'') && t.ends_with('\'') && t.len() >= 2 {
        t[1..t.len() - 1].replace("''", "'")
    } else if t.starts_with('"') && t.ends_with('"') && t.len() >= 2 {
        t[1..t.len() - 1].to_string()
    } else {
        t.to_string()
    }
}

fn split_tmdl_assignment(input: &str) -> (&str, Option<String>) {
    let mut in_single = false;
    let bytes = input.as_bytes();
    for (idx, &b) in bytes.iter().enumerate() {
        if b == b'\'' {
            in_single = !in_single;
        } else if b == b'=' && !in_single {
            let lhs = input[..idx].trim();
            let rhs = input[idx + 1..].trim().to_string();
            return (lhs, Some(rhs));
        }
    }
    (input.trim(), None)
}

fn parse_tmdl_column_ref(raw: &str) -> (String, String) {
    // Supports: Table.Column, 'Table Name'.Column, 'Table Name'.'Col Name'
    let mut in_single = false;
    for (idx, ch) in raw.char_indices() {
        if ch == '\'' {
            in_single = !in_single;
        } else if ch == '.' && !in_single {
            let tbl = unquote_tmdl_name(&raw[..idx]);
            let col = unquote_tmdl_name(&raw[idx + 1..]);
            return (tbl, col);
        }
    }
    (String::new(), unquote_tmdl_name(raw))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acme_measure_metadata_is_not_dax_and_nested_calc_items_survive() {
        let sample = "table Orders\n\tmeasure 'Sales (Scaled)' = [Total Sales]\n\t\tdisplayFolder: Sales\n\t\tformatStringDefinition =\n\t\t\tIF(TRUE(), \"0\", \"1\")\n\tmeasure 'Sales All Stores' = CALCULATE([Total Sales], ALL(Stores))\n\t\tisHidden\n\t\tformatString: 0.00\n\tmeasure 'Multiline' =\n\t\t\tSUMX(Orders, Orders[Quantity] * Orders[Unit Price])\n\t\tformatString: 0.00\n";
        let t=parse_table_tmdl(sample).unwrap();
        assert_eq!(t.measures[0].expression,"[Total Sales]");
        assert_eq!(t.measures[1].expression,"CALCULATE([Total Sales], ALL(Stores))");
        assert_eq!(t.measures[2].expression,"SUMX(Orders, Orders[Quantity] * Orders[Unit Price])");
        let g=parse_table_tmdl("table 'Time Calc'\n\tcalculationGroup\n\t\tprecedence: 10\n\t\tcalculationItem Current = SELECTEDMEASURE()\n\t\t\tordinal: 0\n\t\tcalculationItem YTD = CALCULATE(SELECTEDMEASURE(), DATESYTD('Date'[Date]))\n\t\t\tordinal: 1\n\tcolumn Name\n\t\tdataType: string\n").unwrap().calculation_group.unwrap();
        assert_eq!(g.precedence,10);
        assert_eq!(g.items.len(),2);
        assert_eq!(g.items[0].expression,"SELECTEDMEASURE()");
        assert_eq!(g.items[1].ordinal,1);
    }

    #[test]
    fn test_parse_table_tmdl_calculation_group() {
        // v0.12 Frente A2: standard Power BI TMDL grammar (docs.microsoft.com
        // "Calculation groups in Power BI Desktop" / sqlbi.com).
        let sample = r#"table 'Time Intelligence'
	lineageTag: abc-123

	calculationGroup
		precedence: 10

	calculationItem Current =
			```
			SELECTEDMEASURE()
			```
		ordinal: 0

	calculationItem 'YTD' =
			```
			CALCULATE(SELECTEDMEASURE(), DATESYTD('Date'[Date]))
			```
		ordinal: 1
		formatStringDefinition =
				```
				SELECTEDMEASUREFORMATSTRING()
				```

	column 'Name'
		dataType: string
		isHidden

	partition 'Time Intelligence' = calculationGroup
"#;
        let tbl = parse_table_tmdl(sample).expect("parse tmdl");
        assert_eq!(tbl.name, "Time Intelligence");
        let cg = tbl.calculation_group.expect("calculation group");
        assert_eq!(cg.precedence, 10);
        assert_eq!(cg.items.len(), 2);
        assert_eq!(cg.items[0].name, "Current");
        assert_eq!(cg.items[0].expression, "SELECTEDMEASURE()");
        assert_eq!(cg.items[0].ordinal, 0);
        assert_eq!(cg.items[1].name, "YTD");
        assert!(cg.items[1].expression.contains("DATESYTD"));
        assert_eq!(cg.items[1].ordinal, 1);
        assert_eq!(cg.items[1].format_string_expression.as_deref(), Some("SELECTEDMEASUREFORMATSTRING()"));
        // The grouping column (`DaxModel::calc_groups` picks the table's own
        // column) still parses normally, unaffected by the calc group block.
        assert_eq!(tbl.columns.len(), 1);
        assert_eq!(tbl.columns[0].name, "Name");
    }

    #[test]
    fn test_parse_role_tmdl_single_table_permission() {
        let sample = r#"role 'Gerente Regional'
	modelPermission: read

	tablePermission 'd_Cliente' = [Cidade] = "Curitiba"
"#;
        let role = parse_role_tmdl(sample).expect("parse role");
        assert_eq!(role.name, "Gerente Regional");
        assert_eq!(role.model_permission, "read");
        assert_eq!(role.table_permissions.len(), 1);
        assert_eq!(role.table_permissions[0].table, "d_Cliente");
        assert_eq!(role.table_permissions[0].filter_expression, "[Cidade] = \"Curitiba\"");
    }

    #[test]
    fn test_parse_role_tmdl_without_role_declaration_returns_none() {
        assert!(parse_role_tmdl("modelPermission: read\n").is_none());
    }

    #[test]
    fn test_parse_table_tmdl_with_measures_and_partition() {
        let sample = r#"table 'f_Vendas Real'
	lineageTag: abc-123

	measure 'Faturamento Total' = SUM('f_Vendas Real'[Valor])
		formatString: "R$ #,0.00"
		displayFolder: Financeiro

	measure 'Ticket Médio' =
			```
			DIVIDE([Faturamento Total], COUNTROWS('f_Vendas Real'))
			```
		formatString: #,0.00

	column DataVenda
		dataType: dateTime
		formatString: dd/MM/yyyy

	column Valor
		dataType: double

	column Margem = [Valor] * 0.2
		dataType: double

	partition 'f_Vendas Real' = m
		mode: import
		source =
			let
			    Fonte = Csv.Document(File.Contents("vendas.csv"))
			in
			    Fonte
"#;

        let tbl = parse_table_tmdl(sample).expect("parse tmdl");
        assert_eq!(tbl.name, "f_Vendas Real");
        assert_eq!(tbl.measures.len(), 2);
        assert_eq!(tbl.measures[0].name, "Faturamento Total");
        assert_eq!(tbl.measures[0].expression, "SUM('f_Vendas Real'[Valor])");
        assert_eq!(tbl.measures[0].display_folder.as_deref(), Some("Financeiro"));
        assert_eq!(tbl.measures[1].name, "Ticket Médio");
        assert!(tbl.measures[1].expression.contains("DIVIDE"));
        assert_eq!(tbl.columns.len(), 3);
        assert_eq!(tbl.columns[0].data_type, "date");
        assert_eq!(tbl.columns[1].data_type, "number");
        assert!(tbl.columns[2].is_calculated);
        assert_eq!(tbl.partitions.len(), 1);
        assert!(tbl.partitions[0].expression.contains("Csv.Document"));
    }

    #[test]
    fn test_parse_relationships_tmdl() {
        let sample = r#"relationship rel_vendas_clientes
	fromColumn: 'f_Vendas Real'.ClienteId
	toColumn: d_Clientes.'ID Cliente'
	crossFilteringBehavior: bothDirections
	securityFilteringBehavior: none
	isActive: true
"#;
        let rels = parse_relationships_tmdl(sample);
        assert_eq!(rels.len(), 1);
        assert_eq!(rels[0].from_table, "f_Vendas Real");
        assert_eq!(rels[0].from_column, "ClienteId");
        assert_eq!(rels[0].to_table, "d_Clientes");
        assert_eq!(rels[0].to_column, "ID Cliente");
        assert_eq!(rels[0].cross_filter_direction, "both");
        assert_eq!(rels[0].security_filter_direction.as_deref(),Some("none"));
        assert!(rels[0].is_active);
    }
}

#[cfg(test)]
mod multiline_column_regression {
    #[test]
    fn imports_calculated_columns_without_consuming_metadata(){
        let t=super::parse_table_tmdl("table Products\n\tcolumn Price\n\t\tdataType: double\n\tcolumn 'Price Band' =\n\t\t\tSWITCH(TRUE(),\n\t\t\t Products[Price] < 50, \"Low\", \"High\")\n\t\tdataType: string\n\t\tannotation Test = 1\n\tcolumn Fenced =\n\t\t\t```\n\t\t\tProducts[Price] * 2\n\t\t\t```\n\t\tdataType: double\n").unwrap();
        assert_eq!(t.columns[1].expression.as_deref(),Some("SWITCH(TRUE(),\nProducts[Price] < 50, \"Low\", \"High\")"));
        assert_eq!(t.columns[2].expression.as_deref(),Some("Products[Price] * 2"));
        assert!(t.columns[0].expression.is_none());
    }
}
