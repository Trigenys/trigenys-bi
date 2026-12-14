//! Frente A (v0.13): unicidade de coluna vinda do motor Rust.
//!
//! O editor de relacionamentos (`src/components/model/**`) usava
//! `table.rows` do frontend (um `Set` de valores crus) para sugerir
//! cardinalidade e validar o que o usuário escolheu — o que ignorava
//! tabelas carregadas via DuckDB além do preview de 5.000 linhas e não
//! normalizava os valores como o motor faz de verdade. Este comando
//! devolve a unicidade calculada com as mesmas `ValueKey` normalizadas
//! usadas pelo resto do motor (ver `dax::ValueKey` / `DaxValue::value_key`),
//! sobre a tabela inteira já sincronizada em `DaxModel` (ver
//! `docs/V013.md`, item A, "Unicidade vinda do motor").
//!
//! O frontend usa este comando tanto na sugestão de cardinalidade quanto
//! na validação (`checkRelationshipCardinality`); o cálculo local em
//! `relationshipRules.ts` fica só como fallback (ex.: fora do runtime
//! Tauri, em testes, ou se o comando falhar).

use super::{DaxModel, DaxValue, ValueKey};
use crate::AppState;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use tauri::State;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnUniquenessResult {
    /// Linhas não vazias consideradas (exclui blanks).
    pub total: usize,
    /// Valores distintos entre as `total` linhas não vazias.
    pub distinct: usize,
    /// Linhas com valor vazio/nulo na coluna (nem contam em `total`/`distinct`).
    pub blanks: usize,
    /// `total > 0 && distinct == total` — nenhum valor repetido.
    pub is_unique: bool,
    /// Até 5 valores (como string, formatados como o motor exibiria) que
    /// aparecem repetidos — mostrados na dica de validação quando a
    /// cardinalidade escolhida não é compatível com os dados.
    pub sample_duplicates: Vec<String>,
}

/// Lógica pura (sem Tauri), testável direto: unicidade de `table[column]`
/// no `DaxModel` já sincronizado. `table`/`column` são comparados
/// case-insensitive, como o resto do motor faz (`col_index`/chaves do
/// `DaxModel::tables` são sempre minúsculas).
pub fn compute_column_uniqueness(
    model: &DaxModel,
    table: &str,
    column: &str,
) -> Result<ColumnUniquenessResult, String> {
    let tkey = table.to_lowercase();
    let tbl = model
        .tables
        .get(&tkey)
        .ok_or_else(|| format!("Tabela '{}' não encontrada no motor.", table))?;
    let ckey = column.to_lowercase();
    let col_idx = *tbl
        .col_index
        .get(&ckey)
        .ok_or_else(|| format!("Coluna '{}' não encontrada em '{}'.", column, table))?;

    // ValueKey -> (contagem, texto de exibição da primeira ocorrência).
    let mut counts: HashMap<ValueKey, (usize, String)> = HashMap::new();
    let mut blanks = 0usize;
    let mut total = 0usize;

    for row in &tbl.rows {
        let value: Option<&DaxValue> = row.get(col_idx);
        let key = value.map(DaxValue::value_key).unwrap_or(ValueKey::Blank);
        if key == ValueKey::Blank {
            blanks += 1;
            continue;
        }
        total += 1;
        let entry = counts
            .entry(key)
            .or_insert_with(|| (0, value.map(|v| v.to_json().to_string()).unwrap_or_default()));
        entry.0 += 1;
    }

    let distinct = counts.len();
    let mut sample_duplicates: Vec<String> = counts
        .values()
        .filter(|(count, _)| *count > 1)
        .map(|(_, display)| display.clone())
        .collect();
    sample_duplicates.sort();
    sample_duplicates.truncate(5);

    Ok(ColumnUniquenessResult {
        total,
        distinct,
        blanks,
        is_unique: total > 0 && distinct == total,
        sample_duplicates,
    })
}

#[tauri::command]
pub fn column_uniqueness(
    state: State<'_, AppState>,
    table: String,
    column: String,
) -> Result<ColumnUniquenessResult, String> {
    let guard = state
        .dax_model
        .lock()
        .map_err(|_| "Lock DaxModel corrompido".to_string())?;
    compute_column_uniqueness(&guard, &table, &column)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dax::{DaxModelSyncPayload, DaxTableInput};
    use std::collections::HashMap as Map;
    use serde_json::json;

    fn table_input(name: &str, columns: &[&str], rows: Vec<serde_json::Value>) -> DaxTableInput {
        let raw_rows: Vec<serde_json::Map<String, serde_json::Value>> = rows
            .into_iter()
            .map(|r| r.as_object().cloned().expect("row must be an object"))
            .collect();
        DaxTableInput {
            name: name.into(),
            columns: columns.iter().map(|c| c.to_string()).collect(),
            rows: raw_rows,
            column_types: vec![],
            duckdb_table: None,
            sort_by_columns: Map::new(),
            is_calculated: false,
            expression: None,
            calculated_columns: Map::new(),
            calculation_group: None,
            column_format_strings: Map::new(),
        }
    }

    /// `sync_from_payload` SUBSTITUI `model.tables` a cada chamada — então
    /// todas as tabelas de um cenário precisam ir num único payload (nunca
    /// uma chamada por tabela, que apagaria a anterior).
    fn sync_tables(model: &mut DaxModel, tables: Vec<DaxTableInput>) {
        model.sync_from_payload(DaxModelSyncPayload { tables, relationships: vec![], measures: vec![], functions: vec![] });
    }

    fn sync_table(model: &mut DaxModel, name: &str, columns: &[&str], rows: Vec<serde_json::Value>) {
        sync_tables(model, vec![table_input(name, columns, rows)]);
    }

    #[test]
    fn unique_column_has_no_duplicates() {
        let mut model = DaxModel::new();
        sync_table(
            &mut model,
            "dCalendario",
            &["Data"],
            vec![json!({"Data": "2026-01-01"}), json!({"Data": "2026-01-02"}), json!({"Data": "2026-01-03"})],
        );
        let r = compute_column_uniqueness(&model, "dCalendario", "Data").unwrap();
        assert_eq!(r.total, 3);
        assert_eq!(r.distinct, 3);
        assert_eq!(r.blanks, 0);
        assert!(r.is_unique);
        assert!(r.sample_duplicates.is_empty());
    }

    #[test]
    fn repeated_column_reports_sample_duplicates() {
        let mut model = DaxModel::new();
        sync_table(
            &mut model,
            "fAberturas",
            &["Categoria"],
            vec![
                json!({"Categoria": "A"}),
                json!({"Categoria": "A"}),
                json!({"Categoria": "B"}),
                json!({"Categoria": "B"}),
                json!({"Categoria": "B"}),
                json!({"Categoria": "C"}),
            ],
        );
        let r = compute_column_uniqueness(&model, "fAberturas", "Categoria").unwrap();
        assert_eq!(r.total, 6);
        assert_eq!(r.distinct, 3);
        assert!(!r.is_unique);
        // "A" e "B" repetem, "C" não.
        assert_eq!(r.sample_duplicates.len(), 2);
    }

    #[test]
    fn blanks_are_excluded_from_total_and_distinct() {
        let mut model = DaxModel::new();
        sync_table(
            &mut model,
            "t",
            &["Col"],
            vec![json!({"Col": "x"}), json!({"Col": null}), json!({"Col": ""}), json!({"Col": "y"})],
        );
        let r = compute_column_uniqueness(&model, "t", "Col").unwrap();
        assert_eq!(r.total, 2);
        assert_eq!(r.distinct, 2);
        assert_eq!(r.blanks, 2);
        assert!(r.is_unique);
    }

    #[test]
    fn case_insensitive_table_and_column_lookup() {
        let mut model = DaxModel::new();
        sync_table(&mut model, "dCalendario", &["Mês/Ano"], vec![json!({"Mês/Ano": "01/2026"})]);
        let r = compute_column_uniqueness(&model, "DCALENDARIO", "mês/ano").unwrap();
        assert_eq!(r.total, 1);
        assert!(r.is_unique);
    }

    #[test]
    fn unknown_table_is_an_error_not_a_silent_default() {
        let model = DaxModel::new();
        let err = compute_column_uniqueness(&model, "Ghost", "Col").unwrap_err();
        assert!(err.contains("Ghost"));
    }

    #[test]
    fn unknown_column_is_an_error_not_a_silent_default() {
        let mut model = DaxModel::new();
        sync_table(&mut model, "t", &["Col"], vec![json!({"Col": "x"})]);
        let err = compute_column_uniqueness(&model, "t", "Nope").unwrap_err();
        assert!(err.contains("Nope"));
    }

    /// Caso Rhino do contrato (docs/V013.md, item A): `fAberturas[Mês/Ano]`
    /// é único e `dCalendario[Mês/Ano]` repete (um mês tem várias aberturas
    /// no calendário expandido por dia) — sugere 1:N com fAberturas no lado
    /// "1". Números sintéticos, derivados à mão para refletir a forma real
    /// dos dados (meses sem repetição de um lado, dias do mês do outro);
    /// não são extraídos do .pbix do Luis (fora do escopo de automação
    /// deste ambiente), mas a forma dos dados é a mesma descrita no
    /// contrato e cobre a mesma decisão de produto.
    #[test]
    fn rhino_mes_ano_unique_in_faberturas_duplicated_in_dcalendario() {
        let mut model = DaxModel::new();
        // fAberturas: uma linha por mês (12 meses), Mês/Ano não repete.
        let meses_unicos: Vec<serde_json::Value> = (1..=12).map(|m| json!({"Mês/Ano": format!("{:02}/2026", m)})).collect();
        // dCalendario: expandido por dia (até 28 dias), Mês/Ano repete.
        let meses_repetidos: Vec<serde_json::Value> = (1..=12)
            .flat_map(|m| (1..=28).map(move |_| json!({"Mês/Ano": format!("{:02}/2026", m)})))
            .collect();
        sync_tables(
            &mut model,
            vec![
                table_input("fAberturas", &["Mês/Ano"], meses_unicos),
                table_input("dCalendario", &["Mês/Ano"], meses_repetidos),
            ],
        );

        let from_stats = compute_column_uniqueness(&model, "fAberturas", "Mês/Ano").unwrap();
        let to_stats = compute_column_uniqueness(&model, "dCalendario", "Mês/Ano").unwrap();

        assert!(from_stats.is_unique, "fAberturas[Mês/Ano] deveria ser único");
        assert!(!to_stats.is_unique, "dCalendario[Mês/Ano] deveria repetir (expandido por dia)");
        // A decisão de produto (1:N com fAberturas no lado "1") é tomada em
        // `relationshipRules.suggestCardinalityFromStats` (TS) a partir
        // destes dois resultados — ver relationshipRules.test.ts.
    }

    /// Segundo caso Rhino do contrato: `fAberturas[Data]` x
    /// `dCalendario[Data]`, ambos únicos -> sugere 1:1.
    #[test]
    fn rhino_data_unique_on_both_sides_suggests_one_to_one() {
        let mut model = DaxModel::new();
        let datas: Vec<serde_json::Value> = (1..=12).map(|m| json!({"Data": format!("2026-{:02}-01", m)})).collect();
        sync_tables(
            &mut model,
            vec![table_input("fAberturas", &["Data"], datas.clone()), table_input("dCalendario", &["Data"], datas)],
        );

        let from_stats = compute_column_uniqueness(&model, "fAberturas", "Data").unwrap();
        let to_stats = compute_column_uniqueness(&model, "dCalendario", "Data").unwrap();
        assert!(from_stats.is_unique);
        assert!(to_stats.is_unique);
    }
}
