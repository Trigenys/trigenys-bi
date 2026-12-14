//! v0.13 Rodada 2 (Frente F): extraído de `dax/mod.rs` (só MOVE) —
//! `DaxValue` (valor tipado do motor DAX 2.0) e seus auxiliares.
//! Re-exportado em `dax::mod` (`pub use value::DaxValue;`).
use super::ValueKey;
use crate::dax::functions;
use crate::dax::ColumnType;
use serde_json::Value as JsonValue;

/// DAX engine 2.0 typed value. Storage stays row-based (`Vec<Vec<DaxValue>>`)
/// for now; only the value representation changes (see docs/RUST_ENGINE_2.md
/// §2.1). `DateTime` stores a DAX/Excel serial number: whole days since
/// 1899-12-30, fractional part = time of day.
#[derive(Debug, Clone, PartialEq)]
pub enum DaxValue {
    Blank,
    Boolean(bool),
    Integer(i64),
    Decimal(f64),
    /// Scaled by 10_000 (4 decimal places), DAX's native currency precision.
    Currency(i64),
    DateTime(f64),
    Text(String),
}

/// Relative "width" of a numeric kind used to decide the result type of an
/// arithmetic operation between two `DaxValue`s (DAX promotion rules).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum NumKind {
    Integer,
    Decimal,
    Currency,
}

impl DaxValue {
    /// Smart numeric constructor: integral finite values become `Integer`,
    /// everything else (fractional, NaN, Infinity) becomes `Decimal`. Used by
    /// scalar functions that don't have a stronger type opinion (ROUND, ABS,
    /// literals, ...).
    pub fn number_smart(n: f64) -> DaxValue {
        if n.is_finite() && n.fract() == 0.0 && n.abs() < 9.0e15 {
            DaxValue::Integer(n as i64)
        } else {
            DaxValue::Decimal(n)
        }
    }

    pub fn is_blank(&self) -> bool {
        matches!(self, DaxValue::Blank)
    }

    pub fn is_numeric(&self) -> bool {
        matches!(
            self,
            DaxValue::Integer(_) | DaxValue::Decimal(_) | DaxValue::Currency(_) | DaxValue::Boolean(_) | DaxValue::Blank
        )
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            DaxValue::Blank => Some(0.0),
            DaxValue::Integer(n) => Some(*n as f64),
            DaxValue::Decimal(n) => Some(*n),
            DaxValue::Currency(c) => Some(*c as f64 / 10_000.0),
            DaxValue::DateTime(s) => Some(*s),
            DaxValue::Boolean(b) => Some(if *b { 1.0 } else { 0.0 }),
            DaxValue::Text(s) => s.trim().replace(',', ".").parse::<f64>().ok(),
        }
    }

    /// Date value (DAX serial, days since 1899-12-30) for either a native
    /// `DateTime` or a `Text` cell holding an ISO date/datetime string. Lets
    /// date arithmetic work uniformly whether a column was synced with an
    /// explicit `date` type or still holds legacy ISO text.
    pub fn as_date_serial(&self) -> Option<f64> {
        match self {
            DaxValue::DateTime(s) => Some(*s),
            DaxValue::Text(s) => functions::parse_iso_to_serial(s),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> bool {
        match self {
            DaxValue::Blank => false,
            DaxValue::Boolean(b) => *b,
            DaxValue::Integer(n) => *n != 0,
            DaxValue::Decimal(n) => *n != 0.0,
            DaxValue::Currency(c) => *c != 0,
            DaxValue::DateTime(s) => *s != 0.0,
            DaxValue::Text(s) => {
                let l = s.trim().to_lowercase();
                !l.is_empty() && l != "false" && l != "0" && l != "não" && l != "nao"
            }
        }
    }

    pub fn as_display_string(&self) -> String {
        match self {
            DaxValue::Blank => String::new(),
            DaxValue::Integer(n) => n.to_string(),
            DaxValue::Decimal(n) => {
                if (n.fract()).abs() < 1e-12 && n.is_finite() {
                    format!("{}", *n as i64)
                } else {
                    n.to_string()
                }
            }
            DaxValue::Currency(c) => {
                let v = *c as f64 / 10_000.0;
                if (v.fract()).abs() < 1e-12 {
                    format!("{}", v as i64)
                } else {
                    format!("{:.4}", v).trim_end_matches('0').trim_end_matches('.').to_string()
                }
            }
            DaxValue::DateTime(s) => functions::serial_to_iso(*s),
            DaxValue::Text(s) => s.clone(),
            DaxValue::Boolean(b) => b.to_string(),
        }
    }

    /// String-keyed dedup key (BTreeMap/HashSet grouping, LOOKUPVALUE,
    /// SUMMARIZE row identity, ...). Not used for `FilterContext` membership
    /// anymore (see `value_key`), kept for all the places that merely need a
    /// stable, order-friendly identity string for a cell.
    pub fn canonical_key(&self) -> String {
        match self {
            DaxValue::Blank => "__BLANK__".to_string(),
            DaxValue::Integer(n) => format!("n:{}", n),
            DaxValue::Decimal(n) => {
                if (n.fract()).abs() < 1e-9 {
                    format!("n:{}", n.round() as i64)
                } else {
                    format!("n:{:.6}", n)
                }
            }
            DaxValue::Currency(c) => {
                let v = *c as f64 / 10_000.0;
                if (v.fract()).abs() < 1e-9 {
                    format!("n:{}", v.round() as i64)
                } else {
                    format!("n:{:.6}", v)
                }
            }
            DaxValue::DateTime(s) => format!("t:{}", functions::serial_to_iso(*s).get(..10).unwrap_or("")),
            DaxValue::Boolean(b) => format!("b:{}", b),
            DaxValue::Text(s) => {
                let t = s.trim();
                if let Ok(n) = t.parse::<f64>() {
                    if n.is_finite() {
                        return DaxValue::number_smart(n).canonical_key();
                    }
                }
                if t.is_ascii()
                    && t.len() >= 19
                    && (t.as_bytes()[10] == b'T' || t.as_bytes()[10] == b' ')
                    && t[11..].starts_with("00:00:00")
                {
                    let date_part = &t[..10];
                    if date_part.bytes().enumerate().all(|(i, b)| {
                        if i == 4 || i == 7 {
                            b == b'-'
                        } else {
                            b.is_ascii_digit()
                        }
                    }) {
                        return format!("t:{}", date_part);
                    }
                }
                format!("t:{}", t.to_lowercase())
            }
        }
    }

    /// Typed, hashable filter-set key. Numeric kinds (Integer/Decimal/
    /// Currency/Boolean) normalize to the same `Num` bucket so `2024` and
    /// `2024.0` and a `$2024.00` currency all match one slicer selection.
    /// Dates normalize to `Date` regardless of whether the cell is a native
    /// `DateTime` or legacy ISO `Text`. A `Text` cell that doesn't parse as a
    /// number or a date becomes a lowercase `Text` key.
    pub fn value_key(&self) -> ValueKey {
        match self {
            DaxValue::Blank => ValueKey::Blank,
            DaxValue::Boolean(b) => ValueKey::Bool(*b),
            DaxValue::Integer(n) => ValueKey::Num(n.saturating_mul(1_000_000)),
            DaxValue::Decimal(n) => ValueKey::Num((n * 1_000_000.0).round() as i64),
            DaxValue::Currency(c) => ValueKey::Num(((*c as f64 / 10_000.0) * 1_000_000.0).round() as i64),
            DaxValue::DateTime(s) => ValueKey::Date((*s * 86_400.0).round() as i64),
            // Estrito: texto só casa com texto (comparação sem diferenciar
            // maiúsculas, como no DAX). A conversão de valores vindos do JSON
            // (slicers, filtros de visual) é feita pelo tipo da coluna em
            // `build_filter_context`, não adivinhando aqui.
            DaxValue::Text(s) => {
                let t = s.trim();
                if t.is_empty() {
                    ValueKey::Blank
                } else {
                    ValueKey::Text(t.to_lowercase())
                }
            }
        }
    }

    fn num_kind(&self) -> NumKind {
        match self {
            DaxValue::Currency(_) => NumKind::Currency,
            DaxValue::Decimal(_) | DaxValue::DateTime(_) => NumKind::Decimal,
            DaxValue::Integer(_) | DaxValue::Boolean(_) | DaxValue::Blank => NumKind::Integer,
            DaxValue::Text(s) => match s.trim().replace(',', ".").parse::<f64>() {
                Ok(n) if n.fract() == 0.0 && n.is_finite() => NumKind::Integer,
                _ => NumKind::Decimal,
            },
        }
    }

    fn currency_scaled(&self) -> i64 {
        match self {
            DaxValue::Currency(c) => *c,
            DaxValue::Integer(n) => n.saturating_mul(10_000),
            _ => (self.as_f64().unwrap_or(0.0) * 10_000.0).round() as i64,
        }
    }

    /// `+` with DAX type promotion: Integer+Integer stays Integer, anything
    /// touching Currency stays Currency (exact when both sides are already
    /// Currency/Integer), anything touching Decimal (or non-integral Text)
    /// promotes to Decimal. BLANK coerces to 0 when paired with a non-blank
    /// value, and BLANK + BLANK = BLANK.
    pub fn dax_add(&self, other: &DaxValue) -> DaxValue {
        if self.is_blank() && other.is_blank() {
            return DaxValue::Blank;
        }
        match self.num_kind().max(other.num_kind()) {
            NumKind::Currency => DaxValue::Currency(self.currency_scaled() + other.currency_scaled()),
            NumKind::Decimal => DaxValue::Decimal(self.as_f64().unwrap_or(0.0) + other.as_f64().unwrap_or(0.0)),
            NumKind::Integer => DaxValue::Integer(self.as_f64().unwrap_or(0.0).round() as i64 + other.as_f64().unwrap_or(0.0).round() as i64),
        }
    }

    pub fn dax_sub(&self, other: &DaxValue) -> DaxValue {
        if self.is_blank() && other.is_blank() {
            return DaxValue::Blank;
        }
        match self.num_kind().max(other.num_kind()) {
            NumKind::Currency => DaxValue::Currency(self.currency_scaled() - other.currency_scaled()),
            NumKind::Decimal => DaxValue::Decimal(self.as_f64().unwrap_or(0.0) - other.as_f64().unwrap_or(0.0)),
            NumKind::Integer => DaxValue::Integer(self.as_f64().unwrap_or(0.0).round() as i64 - other.as_f64().unwrap_or(0.0).round() as i64),
        }
    }

    /// `*` with promotion: Currency*Integer (either order) stays Currency.
    pub fn dax_mul(&self, other: &DaxValue) -> DaxValue {
        match self.num_kind().max(other.num_kind()) {
            NumKind::Currency => {
                let a = self.as_f64().unwrap_or(0.0);
                let b = other.as_f64().unwrap_or(0.0);
                DaxValue::Currency((a * b * 10_000.0).round() as i64)
            }
            NumKind::Decimal => DaxValue::Decimal(self.as_f64().unwrap_or(0.0) * other.as_f64().unwrap_or(0.0)),
            NumKind::Integer => DaxValue::Integer(self.as_f64().unwrap_or(0.0).round() as i64 * other.as_f64().unwrap_or(0.0).round() as i64),
        }
    }

    /// Raw `/` (IEEE754 semantics, can yield Infinity/NaN; `DIVIDE()` handles
    /// the safe BLANK/alternate-result case). Division always yields a
    /// `Decimal` per DAX type rules, even Currency/Currency.
    pub fn dax_div(&self, other: &DaxValue) -> DaxValue {
        DaxValue::Decimal(self.as_f64().unwrap_or(0.0) / other.as_f64().unwrap_or(0.0))
    }

    /// Unary minus, preserving the operand's numeric kind.
    pub fn dax_neg(&self) -> DaxValue {
        match self {
            DaxValue::Integer(n) => DaxValue::Integer(-n),
            DaxValue::Decimal(n) => DaxValue::Decimal(-n),
            DaxValue::Currency(c) => DaxValue::Currency(-c),
            DaxValue::Blank => DaxValue::Blank,
            other => DaxValue::number_smart(-(other.as_f64().unwrap_or(0.0))),
        }
    }

    /// DAX loose equality (`=`): BLANK coerces per operand type (BLANK=0 is
    /// TRUE, BLANK="" is TRUE), numeric kinds compare by value regardless of
    /// representation, Text compares case/trim-insensitively, and a numeric
    /// Text still matches its numeric counterpart ("1" = 1).
    pub fn dax_equals(&self, other: &DaxValue) -> bool {
        match (self, other) {
            (DaxValue::Blank, DaxValue::Blank) => true,
            (DaxValue::Blank, DaxValue::Text(s)) | (DaxValue::Text(s), DaxValue::Blank) => s.trim().is_empty(),
            (DaxValue::Blank, other) | (other, DaxValue::Blank) if other.is_numeric() => {
                other.as_f64().unwrap_or(0.0) == 0.0
            }
            (DaxValue::Boolean(a), DaxValue::Boolean(b)) => a == b,
            (DaxValue::Text(a), DaxValue::Text(b)) => a.trim().eq_ignore_ascii_case(b.trim()),
            _ if self.is_numeric() && other.is_numeric() => {
                (self.as_f64().unwrap_or(0.0) - other.as_f64().unwrap_or(0.0)).abs() < 1e-9
            }
            (DaxValue::DateTime(_), _) | (_, DaxValue::DateTime(_)) => {
                match (self.as_date_serial(), other.as_date_serial()) {
                    (Some(a), Some(b)) => (a - b).abs() < 1e-9,
                    _ => self.canonical_key() == other.canonical_key(),
                }
            }
            _ => self.canonical_key() == other.canonical_key(),
        }
    }

    pub fn strict_equals(&self, other: &DaxValue) -> bool {
        match (self, other) {
            (DaxValue::Blank, DaxValue::Blank) => true,
            (DaxValue::Blank, _) | (_, DaxValue::Blank) => false,
            _ => self.dax_equals(other),
        }
    }

    pub fn to_json(&self) -> JsonValue {
        match self {
            DaxValue::Blank => JsonValue::Null,
            DaxValue::Integer(n) => JsonValue::Number((*n).into()),
            DaxValue::Decimal(n) => serde_json::Number::from_f64(*n)
                .map(JsonValue::Number)
                .unwrap_or(JsonValue::Null),
            DaxValue::Currency(c) => serde_json::Number::from_f64(*c as f64 / 10_000.0)
                .map(JsonValue::Number)
                .unwrap_or(JsonValue::Null),
            DaxValue::DateTime(s) => {
                if s.is_finite() {
                    JsonValue::String(functions::serial_to_iso(*s))
                } else {
                    JsonValue::Null
                }
            }
            DaxValue::Text(s) => JsonValue::String(s.clone()),
            DaxValue::Boolean(b) => JsonValue::Bool(*b),
        }
    }

    /// Untyped JSON -> DaxValue, with best-effort inference when no column
    /// type is known: integral numbers become `Integer`, fractional numbers
    /// `Decimal`, and strings shaped like `YYYY-MM-DD` or
    /// `YYYY-MM-DDT00:00:00` become `DateTime`. Everything else stays `Text`.
    pub fn from_json(v: &JsonValue) -> Self {
        Self::from_json_as(v, None)
    }

    /// JSON -> DaxValue honoring an explicit (or inferred) column type. When
    /// `col_type` is `None`, falls back to the same inference `from_json`
    /// uses.
    pub fn from_json_as(v: &JsonValue, col_type: Option<ColumnType>) -> Self {
        match v {
            JsonValue::Null => DaxValue::Blank,
            JsonValue::Bool(b) => DaxValue::Boolean(*b),
            JsonValue::Number(n) => {
                let f = n.as_f64().unwrap_or(0.0);
                match col_type {
                    Some(ColumnType::Currency) => DaxValue::Currency((f * 10_000.0).round() as i64),
                    Some(ColumnType::Date) => DaxValue::DateTime(f),
                    Some(ColumnType::Decimal) => DaxValue::Decimal(f),
                    Some(ColumnType::Boolean) => DaxValue::Boolean(f != 0.0),
                    Some(ColumnType::Text) => DaxValue::Text(n.to_string()),
                    Some(ColumnType::Integer) | None => DaxValue::number_smart(f),
                }
            }
            JsonValue::String(s) => {
                if s.is_empty() {
                    return DaxValue::Blank;
                }
                match col_type {
                    Some(ColumnType::Date) => functions::parse_iso_to_serial(s)
                        .map(DaxValue::DateTime)
                        .unwrap_or_else(|| DaxValue::Text(s.clone())),
                    Some(ColumnType::Currency) => s
                        .trim()
                        .replace(',', ".")
                        .parse::<f64>()
                        .map(|f| DaxValue::Currency((f * 10_000.0).round() as i64))
                        .unwrap_or_else(|_| DaxValue::Text(s.clone())),
                    Some(ColumnType::Boolean) => {
                        let l = s.trim().to_lowercase();
                        DaxValue::Boolean(l == "true" || l == "1" || l == "sim")
                    }
                    Some(ColumnType::Integer) | Some(ColumnType::Decimal) => s
                        .trim()
                        .replace(',', ".")
                        .parse::<f64>()
                        .map(DaxValue::number_smart)
                        .unwrap_or_else(|_| DaxValue::Text(s.clone())),
                    Some(ColumnType::Text) => DaxValue::Text(s.clone()),
                    None => {
                        if is_iso_date_like(s) {
                            if let Some(serial) = functions::parse_iso_to_serial(s) {
                                return DaxValue::DateTime(serial);
                            }
                        }
                        DaxValue::Text(s.clone())
                    }
                }
            }
            other => DaxValue::Text(other.to_string()),
        }
    }
}

/// `YYYY-MM-DD` or `YYYY-MM-DDT00:00:00` (time-of-day all zero) — the shapes
/// the legacy ISO-text date representation always used, so untyped inference
/// treats them as dates without touching real free-text columns.
pub(crate) fn is_iso_date_like(s: &str) -> bool {
    let t = s.trim();
    if t.len() < 10 || !t.is_char_boundary(10) {
        return false;
    }
    let date_part = &t[..10];
    let shape_ok = date_part.bytes().enumerate().all(|(i, b)| {
        if i == 4 || i == 7 {
            b == b'-'
        } else {
            b.is_ascii_digit()
        }
    });
    if !shape_ok {
        return false;
    }
    if t.len() == 10 {
        return functions::parse_iso_ymd(date_part).is_some();
    }
    if t.len() >= 19 && (t.as_bytes()[10] == b'T' || t.as_bytes()[10] == b' ') && t[11..].starts_with("00:00:00") {
        return functions::parse_iso_ymd(date_part).is_some();
    }
    false
}
