//! `EtlQuery` → DuckDB SQL: a chain of CTEs, one per step, reading from
//! `raw__<query>`.
//!
//! Safety: every identifier goes through [`quote_ident`] and every value
//! through [`lit_str`] / [`lit_scalar`]; nothing coming from the user is ever
//! interpolated raw. Numbers are formatted by Rust from parsed `f64`/`i64`.
//!
//! Hidden columns carried through every CTE:
//! - `__row_idx` (BIGINT): row order. Raw tables materialize it; every step
//!   either keeps it or recomputes it (sort, group, unpivot, joins, append),
//!   and the final SELECT orders by it. This gives `fillDown`/`fillUp`,
//!   `keepTopRows`, `removeDuplicates` (first occurrence) and
//!   `promoteHeaders` (first row) a stable, Power-Query-like order.
//! - `__err__<col>` (BOOLEAN): "this cell is an error". See
//!   [`convert_expr`] / `changeType`: Power Query keeps a failed conversion as
//!   an *error value*, distinct from `null`. DuckDB has no error values, so
//!   `changeType` uses `TRY_CAST`-style conversions (NULL on failure) and sets
//!   `__err__<col> = TRUE` exactly when the source value was **not null, not
//!   an empty/blank string, and the conversion produced NULL**. A genuine
//!   NULL (or "") source gives NULL with the flag FALSE. Excel error cells
//!   (`#N/A`, `#DIV/0!`, …) are loaded as NULL with the flag TRUE.
//!   `removeRowsWithErrors` drops rows whose flags (all, or the listed
//!   columns') are TRUE. Flags follow renames/duplicates/merges and are
//!   dropped by reshaping steps (group, pivot, unpivot, append).


// v0.12 Rodada 3, Frente G: `etl/sql.rs` (~2.160 linhas) dividido por
// familia de etapa (refatoracao pura; so moveu codigo, sem mudar o SQL
// gerado nem os comandos Tauri). `compile_step` virou um despachante: cada
// `StepKind` vai para o modulo da sua familia, que reusa os mesmos
// helpers deste arquivo (`sel`, `qi`, `Chain`, `CompileCtx`, ...) via
// `use super::*;`.
//
// - columns.rs: colunas (renomear, remover, selecionar, duplicar, indice,
//   condicional, personalizada, transformar, dividir, mesclar colunas).
// - rows.rs: linhas (filtrar, duplicatas, ordenar, intervalo, erros).
// - text.rs: texto (substituir valores, preencher, transformar texto).
// - types.rs: tipos (changeType).
// - combine.rs: combinar (mesclar/acrescentar consultas).
// - group.rs: agrupar (groupBy).
// - pivot.rs: pivot/unpivot/transpor/promover e rebaixar cabecalhos.


mod columns;
mod combine;
mod group;
mod pivot;
mod rows;
mod text;
mod types;

use super::custom_expr;
use super::model::*;
use crate::engine::duckdb_store::execute_select_query;
use duckdb::Connection;
use serde_json::Value as JsonValue;
use std::collections::HashSet;

pub const ROW_IDX: &str = "__row_idx";
pub const ERR_PREFIX: &str = "__err__";
const CTE_PREFIX: &str = "__etl_s";
const MAX_PIVOT_VALUES: usize = 1000;

/// `"name"` with embedded quotes doubled.
pub fn quote_ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

fn qi(name: &str) -> String {
    quote_ident(name)
}

/// SQL string literal: `'…'` with `'` doubled. NUL bytes (which cannot be
/// embedded in a C string) are spliced in with `chr(0)`.
pub fn lit_str(s: &str) -> String {
    if s.contains('\0') {
        let parts: Vec<String> = s
            .split('\0')
            .map(|p| format!("'{}'", p.replace('\'', "''")))
            .collect();
        format!("({})", parts.join(" || chr(0) || "))
    } else {
        format!("'{}'", s.replace('\'', "''"))
    }
}

/// SQL numeric literal (always parses back to the same value).
pub fn lit_num(n: f64) -> Result<String, String> {
    if !n.is_finite() {
        return Err("número não finito não suportado".into());
    }
    if n.fract() == 0.0 && n.abs() < 1e15 {
        Ok(format!("{}", n as i64))
    } else {
        Ok(format!("CAST({} AS DOUBLE)", lit_str(&format!("{:e}", n))))
    }
}

pub fn lit_scalar(s: &Scalar) -> Result<String, String> {
    Ok(match s {
        Scalar::Null => "NULL".into(),
        Scalar::Bool(b) => if *b { "TRUE".into() } else { "FALSE".into() },
        Scalar::Number(n) => lit_num(*n)?,
        Scalar::Text(t) => lit_str(t),
    })
}

pub fn raw_table_name(query: &str) -> String {
    format!("raw__{}", query)
}

pub fn flag_name(col: &str) -> String {
    format!("{}{}", ERR_PREFIX, col)
}

pub fn is_hidden(col: &str) -> bool {
    col == ROW_IDX || col.starts_with(ERR_PREFIX)
}

/// Rejects names the engine reserves or that DuckDB cannot carry.
pub fn check_user_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("nome de coluna vazio".into());
    }
    if name.contains('\0') {
        return Err("nome de coluna com caractere NUL".into());
    }
    if is_hidden(name) || name.starts_with(CTE_PREFIX) || name == "__rid" || name == "__src" || name == "__ord" {
        return Err(format!("o nome '{}' é reservado pelo motor ETL", name));
    }
    Ok(())
}

// ------------------------------------------------------------ type helpers

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cat {
    Text,
    Int,
    Float,
    Decimal,
    Date,
    Timestamp,
    Bool,
    Null,
    Other,
}

impl Cat {
    pub fn is_numeric(self) -> bool {
        matches!(self, Cat::Int | Cat::Float | Cat::Decimal)
    }
}

pub fn cat_of(duck_ty: &str) -> Cat {
    let t = duck_ty.trim().to_uppercase();
    match t.as_str() {
        "VARCHAR" | "TEXT" | "STRING" => Cat::Text,
        "BIGINT" | "INTEGER" | "SMALLINT" | "TINYINT" | "HUGEINT" | "UBIGINT" | "UINTEGER" | "USMALLINT"
        | "UTINYINT" | "UHUGEINT" | "INT" | "INT8" | "INT4" => Cat::Int,
        "DOUBLE" | "FLOAT" | "REAL" => Cat::Float,
        "DATE" => Cat::Date,
        "BOOLEAN" | "BOOL" => Cat::Bool,
        "\"NULL\"" | "NULL" => Cat::Null,
        _ if t.starts_with("DECIMAL") || t.starts_with("NUMERIC") => Cat::Decimal,
        _ if t.starts_with("TIMESTAMP") || t == "DATETIME" => Cat::Timestamp,
        _ if t.starts_with("VARCHAR") => Cat::Text,
        _ => Cat::Other,
    }
}

/// Contract type name shown by the preview (`{name, type}`).
pub fn etl_type_name(duck_ty: &str) -> &'static str {
    let t = duck_ty.to_uppercase();
    match cat_of(duck_ty) {
        Cat::Text => "text",
        Cat::Int => "integer",
        Cat::Float => "decimal",
        Cat::Decimal => {
            if t.replace(' ', "").ends_with(",4)") {
                "currency"
            } else {
                "decimal"
            }
        }
        Cat::Date => "date",
        Cat::Timestamp => "datetime",
        Cat::Bool => "boolean",
        Cat::Null | Cat::Other => "text",
    }
}

fn scalar_cat(s: &Scalar) -> Cat {
    match s {
        Scalar::Null => Cat::Null,
        Scalar::Bool(_) => Cat::Bool,
        Scalar::Number(_) => Cat::Float,
        Scalar::Text(_) => Cat::Text,
    }
}

fn cats_compatible(col: Cat, val: Cat) -> bool {
    match (col, val) {
        (_, Cat::Null) | (Cat::Null, _) | (Cat::Other, _) => true,
        (a, b) if a.is_numeric() && b.is_numeric() => true,
        (a, b) => a == b,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DateOrder {
    Dmy,
    Mdy,
    Iso,
}

#[derive(Debug, Clone, Copy)]
pub struct Culture {
    dec: char,
    group: Option<char>,
    order: DateOrder,
}

const INVARIANT: Culture = Culture {
    dec: '.',
    group: Some(','),
    order: DateOrder::Iso,
};

/// Static culture table (never the OS/ICU locale).
pub fn culture_info(c: Option<&str>) -> Result<Culture, String> {
    let Some(c) = c else { return Ok(INVARIANT) };
    let lc = c.trim().to_lowercase();
    let lang = lc.split(['-', '_']).next().unwrap_or("");
    Ok(match (lang, lc.as_str()) {
        (_, "en-us") | ("en", "en") => Culture { dec: '.', group: Some(','), order: DateOrder::Mdy },
        ("en", _) => Culture { dec: '.', group: Some(','), order: DateOrder::Dmy },
        ("pt" | "es" | "it" | "de" | "nl" | "id" | "da" | "tr" | "ro" | "el", _) => {
            Culture { dec: ',', group: Some('.'), order: DateOrder::Dmy }
        }
        ("fr" | "ru" | "pl" | "cs" | "sv" | "fi" | "nb" | "no" | "uk" | "hu" | "sk", _) => {
            Culture { dec: ',', group: Some(' '), order: DateOrder::Dmy }
        }
        ("", _) => INVARIANT,
        _ => return Err(format!("cultura '{}' não suportada", c)),
    })
}

/// Text → DOUBLE honouring the culture's separators; NULL when not a number.
fn text_to_double(t: &str, culture: Culture, typed_text: bool) -> String {
    let mut s = format!("replace(replace(trim({}), ' ', ''), chr(160), '')", t);
    if let Some(g) = culture.group {
        if g != ' ' {
            s = format!("replace({}, {}, '')", s, lit_str(&g.to_string()));
        }
    }
    if culture.dec != '.' {
        s = format!("replace({}, {}, '.')", s, lit_str(&culture.dec.to_string()));
    }
    let cultured = format!("TRY_CAST({} AS DOUBLE)", s);
    if typed_text && culture.dec != '.' {
        // Excel/inline raw tables encode typed number cells canonically
        // ("1234.5"); those must not be re-read with the culture's separators.
        format!(
            "CASE WHEN regexp_full_match(trim({t}), '-?[0-9]+(\\.[0-9]+)?([eE][-+]?[0-9]+)?') THEN TRY_CAST(trim({t}) AS DOUBLE) ELSE {c} END",
            t = t,
            c = cultured
        )
    } else {
        cultured
    }
}

fn date_formats(order: DateOrder, with_time: bool) -> Vec<&'static str> {
    let mut v = match order {
        DateOrder::Dmy => vec!["%d/%m/%Y", "%d-%m-%Y", "%d.%m.%Y", "%d/%m/%y"],
        DateOrder::Mdy => vec!["%m/%d/%Y", "%m-%d-%Y", "%m/%d/%y"],
        DateOrder::Iso => vec!["%Y/%m/%d", "%d/%m/%Y"],
    };
    if with_time {
        let base: Vec<&'static str> = match order {
            DateOrder::Dmy => vec!["%d/%m/%Y %H:%M:%S", "%d/%m/%Y %H:%M"],
            DateOrder::Mdy => vec!["%m/%d/%Y %H:%M:%S", "%m/%d/%Y %I:%M:%S %p", "%m/%d/%Y %H:%M"],
            DateOrder::Iso => vec!["%Y/%m/%d %H:%M:%S"],
        };
        let mut out = base;
        out.append(&mut v);
        v = out;
    }
    v
}

fn text_to_timestamp(t: &str, culture: Culture) -> String {
    let mut parts = vec![format!("TRY_CAST(trim({}) AS TIMESTAMP)", t)];
    for f in date_formats(culture.order, true) {
        parts.push(format!("try_strptime(trim({}), {})", t, lit_str(f)));
    }
    format!("COALESCE({})", parts.join(", "))
}

fn text_to_date(t: &str, culture: Culture, typed_text: bool) -> String {
    let mut parts = vec![
        format!("TRY_CAST(trim({}) AS DATE)", t),
        format!("CAST(TRY_CAST(trim({}) AS TIMESTAMP) AS DATE)", t),
    ];
    for f in date_formats(culture.order, false) {
        parts.push(format!("CAST(try_strptime(trim({}), {}) AS DATE)", t, lit_str(f)));
    }
    if typed_text {
        // Canonical number cell read as an Excel serial date.
        parts.push(serial_to_date(&format!(
            "(CASE WHEN regexp_full_match(trim({t}), '-?[0-9]+(\\.[0-9]+)?') THEN TRY_CAST(trim({t}) AS DOUBLE) END)",
            t = t
        )));
    }
    format!("COALESCE({})", parts.join(", "))
}

fn serial_to_date(x: &str) -> String {
    format!(
        "(CASE WHEN abs({x}) < 2958466 THEN CAST(DATE '1899-12-30' + CAST(floor({x}) AS INTEGER) AS DATE) END)",
        x = x
    )
}

fn serial_to_timestamp(x: &str) -> String {
    format!(
        "(CASE WHEN abs({x}) < 2958466 THEN TIMESTAMP '1899-12-30 00:00:00' + to_microseconds(CAST(round({x} * 86400000000) AS BIGINT)) END)",
        x = x
    )
}

fn number_to_text(x: &str, culture: Culture) -> String {
    let s = format!(
        "(CASE WHEN isfinite(CAST({x} AS DOUBLE)) AND CAST({x} AS DOUBLE) = trunc(CAST({x} AS DOUBLE)) AND abs(CAST({x} AS DOUBLE)) < 1e15 THEN CAST(CAST(CAST({x} AS DOUBLE) AS BIGINT) AS VARCHAR) ELSE CAST(CAST({x} AS DOUBLE) AS VARCHAR) END)",
        x = x
    );
    if culture.dec != '.' {
        format!("replace({}, '.', {})", s, lit_str(&culture.dec.to_string()))
    } else {
        s
    }
}

/// Any value → text, as `Text.From(x, culture)` would.
pub fn to_text(x: &str, cat: Cat, culture: Culture) -> String {
    match cat {
        Cat::Text => x.to_string(),
        Cat::Int => format!("CAST({} AS VARCHAR)", x),
        Cat::Float | Cat::Decimal => number_to_text(x, culture),
        Cat::Date => match culture.order {
            DateOrder::Dmy => format!("strftime({}, '%d/%m/%Y')", x),
            DateOrder::Mdy => format!("strftime({}, '%-m/%-d/%Y')", x),
            DateOrder::Iso => format!("strftime({}, '%Y-%m-%d')", x),
        },
        Cat::Timestamp => match culture.order {
            DateOrder::Dmy => format!("strftime({}, '%d/%m/%Y %H:%M:%S')", x),
            DateOrder::Mdy => format!("strftime({}, '%-m/%-d/%Y %-I:%M:%S %p')", x),
            DateOrder::Iso => format!("strftime({}, '%Y-%m-%d %H:%M:%S')", x),
        },
        Cat::Bool => format!("(CASE WHEN {x} THEN 'true' WHEN NOT {x} THEN 'false' END)", x = x),
        Cat::Null => "CAST(NULL AS VARCHAR)".into(),
        Cat::Other => format!("CAST({} AS VARCHAR)", x),
    }
}

/// Conversion used by `changeType` (and `type` arguments): yields NULL when
/// the value cannot be converted, never raises. `typed_text`: the text came
/// from an Excel/inline raw table where typed cells are encoded canonically.
pub fn convert_expr(x: &str, cat: Cat, target: EtlType, culture: Culture, typed_text: bool) -> String {
    let to_double = |x: &str, cat: Cat| -> String {
        match cat {
            Cat::Text => text_to_double(x, culture, typed_text),
            Cat::Int | Cat::Float | Cat::Decimal => format!("CAST({} AS DOUBLE)", x),
            Cat::Bool => format!("(CASE WHEN {x} THEN 1.0 WHEN NOT {x} THEN 0.0 END)", x = x),
            Cat::Date => format!("CAST(({} - DATE '1899-12-30') AS DOUBLE)", x),
            Cat::Timestamp => format!("(epoch({}) / 86400.0 + 25569.0)", x),
            Cat::Null => "CAST(NULL AS DOUBLE)".into(),
            Cat::Other => format!("TRY_CAST({} AS DOUBLE)", x),
        }
    };
    let body = match target {
        EtlType::Text => return to_text(x, cat, culture),
        EtlType::Integer => match cat {
            Cat::Int => format!("CAST({} AS BIGINT)", x),
            _ => format!("TRY_CAST(round_even({}, 0) AS BIGINT)", to_double(x, cat)),
        },
        EtlType::Decimal => to_double(x, cat),
        EtlType::Currency => format!("TRY_CAST(round_even({}, 4) AS DECIMAL(19,4))", to_double(x, cat)),
        EtlType::Date => match cat {
            Cat::Date => x.to_string(),
            Cat::Timestamp => format!("CAST({} AS DATE)", x),
            Cat::Text => text_to_date(x, culture, typed_text),
            Cat::Int | Cat::Float | Cat::Decimal => serial_to_date(&format!("CAST({} AS DOUBLE)", x)),
            Cat::Null => "CAST(NULL AS DATE)".into(),
            Cat::Bool | Cat::Other => format!("TRY_CAST({} AS DATE)", x),
        },
        EtlType::Datetime => match cat {
            Cat::Timestamp => format!("CAST({} AS TIMESTAMP)", x),
            Cat::Date => format!("CAST({} AS TIMESTAMP)", x),
            Cat::Text => text_to_timestamp(x, culture),
            Cat::Int | Cat::Float | Cat::Decimal => serial_to_timestamp(&format!("CAST({} AS DOUBLE)", x)),
            Cat::Null => "CAST(NULL AS TIMESTAMP)".into(),
            Cat::Bool | Cat::Other => format!("TRY_CAST({} AS TIMESTAMP)", x),
        },
        EtlType::Boolean => match cat {
            Cat::Bool => x.to_string(),
            Cat::Text => format!(
                "(CASE lower(trim({x})) WHEN 'true' THEN TRUE WHEN 'false' THEN FALSE END)",
                x = x
            ),
            Cat::Int | Cat::Float | Cat::Decimal => format!("(CAST({} AS DOUBLE) <> 0)", x),
            Cat::Null => "CAST(NULL AS BOOLEAN)".into(),
            _ => format!("TRY_CAST({} AS BOOLEAN)", x),
        },
    };
    if cat == Cat::Text {
        // "" / blank text converts to null (not an error) for non-text targets.
        format!("(CASE WHEN trim({x}) = '' THEN NULL ELSE {b} END)", x = x, b = body)
    } else {
        body
    }
}

/// "was this conversion an error?" (see module docs).
fn conversion_failed(x: &str, cat: Cat, converted: &str) -> String {
    if cat == Cat::Text {
        format!(
            "({x} IS NOT NULL AND trim({x}) <> '' AND ({c}) IS NULL)",
            x = x,
            c = converted
        )
    } else {
        format!("({x} IS NOT NULL AND ({c}) IS NULL)", x = x, c = converted)
    }
}

/// `Text.Proper`: upper-case letters that follow a non-alphanumeric character.
pub fn proper_sql(x: &str) -> String {
    format!(
        "(CASE WHEN {x} IS NULL THEN NULL ELSE array_to_string(list_transform(range(1, length({x}) + 1), lambda __pq_i: CASE WHEN __pq_i = 1 OR NOT regexp_matches(substr({x}, __pq_i - 1, 1), '[\\p{{L}}\\p{{N}}''’]') THEN upper(substr({x}, __pq_i, 1)) ELSE lower(substr({x}, __pq_i, 1)) END), '') END)",
        x = x
    )
}

/// `Text.Trim`: strips all leading/trailing whitespace (not only spaces).
pub fn trim_ws_sql(x: &str) -> String {
    format!("regexp_replace({}, '^\\s+|\\s+$', '', 'g')", x)
}

/// `Text.Clean`: removes control characters.
pub fn clean_sql(x: &str) -> String {
    format!("regexp_replace({}, '[\\x00-\\x1F\\x7F]', '', 'g')", x)
}

// ------------------------------------------------------------ chain

#[derive(Debug, Clone, PartialEq)]
pub struct ColInfo {
    pub name: String,
    pub ty: String,
}

#[derive(Debug, Clone)]
pub struct Chain {
    pub ctes: Vec<String>,
    pub schema: Vec<ColInfo>,
}

impl Chain {
    pub fn last_cte(&self) -> String {
        qi(&format!("{}{}", CTE_PREFIX, self.ctes.len() - 1))
    }

    fn with_clause(&self) -> String {
        let parts: Vec<String> = self
            .ctes
            .iter()
            .enumerate()
            .map(|(i, body)| format!("{} AS ({})", qi(&format!("{}{}", CTE_PREFIX, i)), body))
            .collect();
        format!("WITH {}", parts.join(",\n"))
    }

    /// `WITH … SELECT <cols> FROM <last> <tail>`
    pub fn select(&self, cols: &str, tail: &str) -> String {
        format!("{}\nSELECT {} FROM {} {}", self.with_clause(), cols, self.last_cte(), tail)
    }

    pub fn visible(&self) -> Vec<&ColInfo> {
        self.schema.iter().filter(|c| !is_hidden(&c.name)).collect()
    }

    pub fn visible_names(&self) -> Vec<String> {
        self.visible().iter().map(|c| c.name.clone()).collect()
    }

    pub fn col(&self, name: &str) -> Option<&ColInfo> {
        self.schema.iter().find(|c| c.name == name)
    }

    fn has_flag(&self, col: &str) -> bool {
        self.col(&flag_name(col)).is_some()
    }

    fn require(&self, name: &str) -> Result<&ColInfo, String> {
        if is_hidden(name) {
            return Err(format!("A coluna '{}' da tabela não foi encontrada.", name));
        }
        self.col(name)
            .ok_or_else(|| format!("A coluna '{}' da tabela não foi encontrada.", name))
    }

    /// Columns (visible + flags) as a select list, `__row_idx` first.
    fn passthrough(&self) -> Vec<String> {
        let mut out = vec![qi(ROW_IDX)];
        out.extend(self.schema.iter().filter(|c| c.name != ROW_IDX).map(|c| qi(&c.name)));
        out
    }

    fn flags(&self) -> Vec<String> {
        self.schema
            .iter()
            .filter(|c| c.name.starts_with(ERR_PREFIX))
            .map(|c| c.name.clone())
            .collect()
    }
}

pub fn describe(conn: &Connection, sql: &str) -> Result<Vec<ColInfo>, String> {
    let mut stmt = conn
        .prepare(&format!("DESCRIBE {}", sql))
        .map_err(|e| clean_err(&e.to_string()))?;
    let rows = stmt
        .query_map([], |r| {
            Ok(ColInfo {
                name: r.get::<_, String>(0)?,
                ty: r.get::<_, String>(1)?,
            })
        })
        .map_err(|e| clean_err(&e.to_string()))?;
    rows.collect::<Result<Vec<_>, _>>().map_err(|e| clean_err(&e.to_string()))
}

/// DuckDB error text without internal CTE names.
pub fn clean_err(e: &str) -> String {
    let mut s = e.to_string();
    if let Some(i) = s.find("\n\nLINE") {
        s.truncate(i);
    }
    s
}

fn check_unique_ci(names: &[String]) -> Result<(), String> {
    let mut seen = HashSet::new();
    for n in names {
        if !seen.insert(n.to_lowercase()) {
            return Err(format!("A coluna '{}' já existe na tabela.", n));
        }
    }
    Ok(())
}

pub struct CompileCtx<'a> {
    pub conn: &'a Connection,
    /// Raw table holds canonically-encoded typed cells (Excel / inline).
    pub typed_text: bool,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Compiled {
    pub chain: Chain,
    /// Number of steps compiled successfully (prefix length).
    pub applied: usize,
    pub failed: Option<(usize, String)>,
    pub warnings: Vec<String>,
}

/// Compiles `raw__<query>` + steps `[0..=upto]` (all if None). Errors only
/// when the raw table itself is missing; step failures are reported in
/// `failed` with the chain cut before the failing step.
pub fn compile(conn: &Connection, q: &EtlQuery, upto: Option<usize>) -> Result<Compiled, String> {
    let raw = raw_table_name(&q.name);
    let base = format!("SELECT * FROM {}", qi(&raw));
    let schema = describe(conn, &base).map_err(|e| {
        format!(
            "Tabela bruta '{}' não carregada (chame etl_load_raw): {}",
            raw, e
        )
    })?;
    let mut chain = Chain {
        ctes: vec![base],
        schema,
    };
    let mut ctx = CompileCtx {
        conn,
        typed_text: matches!(q.source.kind, SourceKind::Excel | SourceKind::Inline),
        warnings: Vec::new(),
    };
    let mut applied = 0;
    let mut failed = None;
    let last = match upto {
        Some(u) => u.min(q.steps.len().saturating_sub(1)),
        None => q.steps.len().saturating_sub(1),
    };
    if !q.steps.is_empty() {
        for (i, step) in q.steps.iter().enumerate().take(last + 1) {
            let res = compile_step(&mut ctx, &chain, &step.kind).and_then(|body| {
                let mut next = chain.clone();
                next.ctes.push(body);
                let schema = describe(conn, &next.select("*", ""))?;
                next.schema = schema;
                Ok(next)
            });
            match res {
                Ok(next) => {
                    chain = next;
                    applied += 1;
                }
                Err(e) => {
                    let label = if step.name.is_empty() { step.kind.op_name().to_string() } else { step.name.clone() };
                    failed = Some((i, format!("Etapa '{}': {}", label, e)));
                    break;
                }
            }
        }
    }
    Ok(Compiled {
        chain,
        applied,
        failed,
        warnings: ctx.warnings,
    })
}

fn sel(items: &[String], from: &str, tail: &str) -> String {
    format!("SELECT {} FROM {} {}", items.join(", "), from, tail)
}

fn cond_sql(chain: &Chain, c: &Cond) -> Result<String, String> {
    Ok(match c {
        Cond::And { and } | Cond::Or { or: and } => {
            if and.is_empty() {
                return Err("condição vazia".into());
            }
            let op = if matches!(c, Cond::And { .. }) { " AND " } else { " OR " };
            let parts = and.iter().map(|x| cond_sql(chain, x)).collect::<Result<Vec<_>, _>>()?;
            format!("({})", parts.join(op))
        }
        Cond::Not { not } => format!("(NOT {})", cond_sql(chain, not)?),
        Cond::Compare(CompareCond { column, op }) => {
            let info = chain.require(column)?;
            let cat = cat_of(&info.ty);
            let col = qi(column);
            // Three-valued like M: relational comparisons with null are null
            // (rows dropped by the outer COALESCE(.., FALSE)), `=`/`<>` treat
            // null as a value (null = null is true).
            let rel = |sym: &str, v: &Scalar| -> Result<String, String> {
                if v.is_null() {
                    return Ok("CAST(NULL AS BOOLEAN)".into());
                }
                if !cats_compatible(cat, scalar_cat(v)) {
                    return Err(format!(
                        "não é possível comparar a coluna '{}' ({}) com {}",
                        column,
                        etl_type_name(&info.ty),
                        lit_scalar(v)?
                    ));
                }
                Ok(format!("({} {} {})", col, sym, lit_scalar(v)?))
            };
            let text_fn = |f: &str, v: &Scalar| -> Result<String, String> {
                let Scalar::Text(t) = v else {
                    return Err(format!("o filtro de texto em '{}' exige um valor de texto", column));
                };
                if !matches!(cat, Cat::Text | Cat::Null | Cat::Other) {
                    return Err(format!("o filtro de texto exige uma coluna de texto ('{}')", column));
                }
                Ok(format!("{}({}, {})", f, col, lit_str(t)))
            };
            let in_list = |values: &[Scalar]| -> Result<String, String> {
                let mut lits = Vec::new();
                let mut has_null = false;
                for v in values {
                    if v.is_null() {
                        has_null = true;
                    } else if cats_compatible(cat, scalar_cat(v)) {
                        lits.push(lit_scalar(v)?);
                    }
                }
                let mut s = if lits.is_empty() {
                    "FALSE".to_string()
                } else {
                    format!("COALESCE({} IN ({}), FALSE)", col, lits.join(", "))
                };
                if has_null {
                    s = format!("({} OR {} IS NULL)", s, col);
                }
                Ok(format!("({})", s))
            };
            match op {
                CondOp::Eq { value } => {
                    if value.is_null() {
                        format!("({} IS NULL)", col)
                    } else if cats_compatible(cat, scalar_cat(value)) {
                        format!("({} IS NOT DISTINCT FROM {})", col, lit_scalar(value)?)
                    } else {
                        "FALSE".into()
                    }
                }
                CondOp::Neq { value } => {
                    if value.is_null() {
                        format!("({} IS NOT NULL)", col)
                    } else if cats_compatible(cat, scalar_cat(value)) {
                        format!("({} IS DISTINCT FROM {})", col, lit_scalar(value)?)
                    } else {
                        "TRUE".into()
                    }
                }
                CondOp::Gt { value } => rel(">", value)?,
                CondOp::Gte { value } => rel(">=", value)?,
                CondOp::Lt { value } => rel("<", value)?,
                CondOp::Lte { value } => rel("<=", value)?,
                CondOp::Contains { value } => text_fn("contains", value)?,
                CondOp::NotContains { value } => format!("(NOT {})", text_fn("contains", value)?),
                CondOp::StartsWith { value } => text_fn("prefix", value)?,
                CondOp::EndsWith { value } => text_fn("suffix", value)?,
                CondOp::IsNull => format!("({} IS NULL)", col),
                CondOp::IsNotNull => format!("({} IS NOT NULL)", col),
                CondOp::IsBlank => {
                    if cat == Cat::Text {
                        format!("({c} IS NULL OR {c} = '')", c = col)
                    } else {
                        format!("({} IS NULL)", col)
                    }
                }
                CondOp::IsNotBlank => {
                    if cat == Cat::Text {
                        format!("({c} IS NOT NULL AND {c} <> '')", c = col)
                    } else {
                        format!("({} IS NOT NULL)", col)
                    }
                }
                CondOp::In { values } => in_list(values)?,
                CondOp::NotIn { values } => format!("(NOT {})", in_list(values)?),
            }
        }
    })
}

fn agg_sql(op: AggOp, col: Option<&str>, filter: &str, all_visible: &[String]) -> Result<String, String> {
    let c = || col.map(qi).ok_or_else(|| "agregação sem coluna".to_string());
    Ok(match op {
        AggOp::Sum => format!("sum({}){}", c()?, filter),
        AggOp::Avg => format!("avg({}){}", c()?, filter),
        AggOp::Min => format!("min({}){}", c()?, filter),
        AggOp::Max => format!("max({}){}", c()?, filter),
        AggOp::Median => format!("median({}){}", c()?, filter),
        AggOp::Count => match col {
            Some(cn) => format!("count({}){}", qi(cn), filter),
            None => format!("count(*){}", filter),
        },
        AggOp::CountRows => format!("count(*){}", filter),
        AggOp::CountDistinct => match col {
            // List.Count(List.Distinct(..)) counts null as one distinct value.
            Some(cn) => format!(
                "(count(DISTINCT {c}){f} + CASE WHEN bool_or({c} IS NULL){f} THEN 1 ELSE 0 END)",
                c = qi(cn),
                f = filter
            ),
            None => {
                if all_visible.is_empty() {
                    format!("LEAST(count(*){}, 1)", filter)
                } else {
                    format!(
                        "count(DISTINCT row({})){}",
                        all_visible.iter().map(|n| qi(n)).collect::<Vec<_>>().join(", "),
                        filter
                    )
                }
            }
        },
    })
}

fn value_or_column_sql(chain: &Chain, v: &ValueOrColumn) -> Result<(String, Cat), String> {
    Ok(match v {
        ValueOrColumn::Column { column } => {
            let info = chain.require(column)?;
            (qi(column), cat_of(&info.ty))
        }
        ValueOrColumn::Value(s) => (lit_scalar(s)?, scalar_cat(s)),
    })
}


fn compile_step(ctx: &mut CompileCtx<'_>, chain: &Chain, kind: &StepKind) -> Result<String, String> {
    let p = chain.last_cte();
    let vis = chain.visible_names();
    match kind {
        StepKind::OpaqueM { .. } => {
            Err("passo em M n\u{e3}o suportado pelo motor (opaqueM); edite-o no Editor Avan\u{e7}ado".into())
        }

        // colunas
        StepKind::RenameColumns { .. }
        | StepKind::RemoveColumns { .. }
        | StepKind::SelectColumns { .. }
        | StepKind::DuplicateColumn { .. }
        | StepKind::ReorderColumns { .. }
        | StepKind::AddIndexColumn { .. }
        | StepKind::AddConditionalColumn { .. }
        | StepKind::AddCustomColumn { .. }
        | StepKind::TransformColumns { .. }
        | StepKind::SplitColumn { .. }
        | StepKind::MergeColumns { .. } => columns::compile_columns_step(ctx, chain, p, vis, kind),

        // linhas
        StepKind::FilterRows { .. }
        | StepKind::SelectWhile { .. }
        | StepKind::RemoveBlankRows
        | StepKind::RemoveRowsWithErrors { .. }
        | StepKind::KeepTopRows { .. }
        | StepKind::RemoveTopRows { .. }
        | StepKind::KeepBottomRows { .. }
        | StepKind::RemoveBottomRows { .. }
        | StepKind::RemoveDuplicates { .. }
        | StepKind::Sort { .. }
        | StepKind::ReverseRows
        | StepKind::KeepRange { .. }
        | StepKind::RemoveRange { .. }
        | StepKind::RemoveAlternateRows { .. }
        | StepKind::KeepDuplicates { .. }
        | StepKind::ReplaceErrors { .. }
        | StepKind::KeepRowsWithErrors { .. } => rows::compile_rows_step(ctx, chain, p, vis, kind),

        // texto
        StepKind::ReplaceValues { .. }
        | StepKind::FillDown { .. }
        | StepKind::FillUp { .. }
        | StepKind::TextTransform { .. } => text::compile_text_step(ctx, chain, p, vis, kind),

        // tipos
        StepKind::ChangeType { .. } => types::compile_types_step(ctx, chain, p, vis, kind),

        // combinar
        StepKind::MergeQueries { .. } | StepKind::AppendQueries { .. } => {
            combine::compile_combine_step(ctx, chain, p, vis, kind)
        }

        // agrupar
        StepKind::GroupBy { .. } => group::compile_group_step(ctx, chain, p, vis, kind),

        // pivot / reshape
        StepKind::PromoteHeaders
        | StepKind::DemoteHeaders
        | StepKind::Transpose
        | StepKind::UnpivotOtherColumns { .. }
        | StepKind::UnpivotColumns { .. }
        | StepKind::Pivot { .. } => pivot::compile_pivot_step(ctx, chain, p, vis, kind),
    }
}

#[cfg(test)]
#[path = "tests_cov.rs"]
mod tests_cov;
