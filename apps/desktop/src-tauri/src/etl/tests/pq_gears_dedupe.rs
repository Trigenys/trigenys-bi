//! Frente C (v0.12): nomes únicos de etapa e coluna no parser M em Rust.
//!
//! M corrompido/escrito à mão pode ter duas ligações `let` com o mesmo
//! identificador — algo que o M de um .pbip saudável nunca produz, mas que
//! o parser aceita sintaticamente. Sem dedupe na importação, a etapa
//! duplicada se autorreferenciaria ao reexportar
//! (`Table.AddColumn(#"Mesclado Adicionado", ...)` dentro da própria etapa
//! "Mesclado Adicionado"), e a segunda coluna "Mesclado" sobrescreveria a
//! primeira na grade. `etl_from_m` deve corrigir os dois casos e manter o
//! round-trip estável.

use crate::etl::m_from::query_from_m;
use crate::etl::m_to::query_to_m;
use crate::etl::model::*;

/// M sintético com duas etapas "Mesclado Adicionado" (mesmo identificador
/// `let`) e, em cada uma, uma coluna nova chamada "Mesclado".
const DUP_M: &str = r#"let
    Source = #table({"A", "B"}, {{1, 2}}),
    #"Mesclado Adicionado" = Table.AddColumn(Source, "Mesclado", each [A] + 1),
    #"Mesclado Adicionado" = Table.AddColumn(#"Mesclado Adicionado", "Mesclado", each [B] + 1),
    Resultado = #"Mesclado Adicionado"
in
    Resultado"#;

#[test]
fn from_m_dedupes_duplicate_step_names_like_power_bi() {
    let parsed = query_from_m("t", DUP_M).expect("query_from_m");
    let names: Vec<&str> = parsed.query.steps.iter().map(|s| s.name.as_str()).collect();

    // As duas etapas "Mesclado Adicionado" (mesmo nome M) ficam com nomes
    // únicos, no estilo do Power BI ("Nome1", sem separador).
    assert!(names.contains(&"Mesclado Adicionado"), "nomes: {:?}", names);
    assert!(names.contains(&"Mesclado Adicionado1"), "nomes: {:?}", names);
    assert_ne!(names.len(), 0);
    // Nenhum nome de etapa se repete.
    let mut sorted = names.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), names.len(), "etapas com nome duplicado: {:?}", names);
}

#[test]
fn from_m_dedupes_duplicate_added_column_names_with_dot_suffix() {
    let parsed = query_from_m("t", DUP_M).expect("query_from_m");
    let added: Vec<&str> = parsed
        .query
        .steps
        .iter()
        .filter_map(|s| match &s.kind {
            StepKind::AddCustomColumn { new_column, .. } => Some(new_column.as_str()),
            _ => None,
        })
        .collect();

    assert!(added.contains(&"Mesclado"), "colunas: {:?}", added);
    assert!(added.contains(&"Mesclado.1"), "colunas: {:?}", added);
    let mut sorted = added.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), added.len(), "colunas novas com nome duplicado: {:?}", added);
}

#[test]
fn from_m_dedupe_round_trips_through_to_m_without_self_reference() {
    let parsed = query_from_m("t", DUP_M).expect("query_from_m");
    let m = query_to_m(&parsed.query).expect("query_to_m");

    // A etapa não pode se referenciar: a expressão de cada ligação só pode
    // conter a referência a ela mesma se também aparecer como alvo de uma
    // ligação ANTERIOR (round-trip saudável nunca produz isso).
    for line in m.lines() {
        if let Some((lhs, rhs)) = line.trim().trim_end_matches(',').split_once(" = ") {
            let lhs = lhs.trim();
            assert!(
                !rhs.contains(lhs),
                "etapa autorreferenciada: {} = {}\nM completo:\n{}",
                lhs,
                rhs,
                m
            );
        }
    }

    // Reimportar o M gerado é estável (idempotente): nenhum nome novo de
    // dedupe é necessário na segunda volta.
    let reparsed = query_from_m("t", &m).expect("query_from_m (round-trip)");
    let names1: Vec<&str> = parsed.query.steps.iter().map(|s| s.name.as_str()).collect();
    let names2: Vec<&str> = reparsed.query.steps.iter().filter(|s| names1.contains(&s.name.as_str())).map(|s| s.name.as_str()).collect();
    assert_eq!(names1, names2, "nomes de etapa não sobrevivem ao round-trip");
}
