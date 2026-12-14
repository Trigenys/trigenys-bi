# Inventário: o que só o motor TypeScript faz (v0.12, Frente A)

Comparação entre `src/engine/functions/**` + `src/engine/expr/evaluator.ts` (dispatch de
funções) e `src/engine/dataEngine.ts` / `src/engine/daxEngine.ts` (recursos de modelo) contra
o registro de funções do Rust (`src-tauri/src/dax/functions.rs`, `src-tauri/src/dax/evaluator.rs`,
`src-tauri/src/dax/evaluator/**`) e a leitura de TMDL (`src-tauri/src/pbi/tmdl.rs`, `pbip.rs`).

Projeto real inspecionado (somente leitura): `~/Documents/Power BI/Rhino/Rhino Bip.SemanticModel`
(`.pbip` com TMDL). Não tem pasta `definition/roles/`, nem `calculationGroup`, nem
`perspective`, nem parâmetros de campo — é um modelo estrela simples (fLançamentos,
dCategorias, dCalendario, dEstrutura, fAberturas, Medidas) com datas automáticas do Power BI
(`DateTableTemplate_*` / `LocalDateTable_*`).

## Como ler a tabela
- **Quem usa**: resultado de grep em `src/components/**`, `src/store/useBiStore.ts` e nos
  leitores `.pbip`/`.pbix` (`src-tauri/src/pbi/pbip.rs`, `pbix.rs`, `tmdl.rs`).
- **No .pbip real?**: achado (ou não) em `Rhino Bip.SemanticModel`.
- **Classe**: PORTAR / REMOVER / JÁ EXISTE NO RUST.

## 1. Grupos de cálculo (`functions/calculationGroups.ts`)
| Item | Quem usa | No .pbip real? | Classe |
|---|---|---|---|
| `SELECTEDMEASURE`, `SELECTEDMEASURENAME`, `SELECTEDMEASUREFORMATSTRING`, `ISSELECTEDMEASURE` | `GovernanceView.tsx` (aba "Grupos de Cálculo"): cria/lista/remove `CalculationGroup`/`CalculationItem` no store (`calculationGroups`, `setCalculationGroups`) e são avaliadas pelo `daxEngine.ts` (`DaxEngine.calculationGroups`, `setCalculationGroups`, `getCalculationGroups`) | **Sim** — `calculationGroup`/`calculationItem` é TMDL padrão do Power BI (docs.microsoft.com "Calculation groups in Power BI Desktop"); o Rhino do Luis simplesmente não usa o recurso, o que **não** significa que ele "não vem do .pbip" | **PORTADO** (v0.12 Frente A2) |

**Correção do inventário anterior:** a entrada original desta rodada dizia "Não (Rhino não tem `calculationGroup` no TMDL)" e concluía daí que o recurso "não vem do .pbip". Isso confundiu "o projeto de teste disponível não usa X" com "X não é um formato padrão do .pbip" — são afirmações diferentes. `calculationGroup`/`calculationItem` é tão padrão quanto `measure`/`relationship`; qualquer `.pbip` real com grupos de cálculo (criados no Power BI Desktop) os grava exatamente nesse formato.

**O que foi portado (v0.12 Frente A2):**
- **Leitura TMDL** (`src-tauri/src/pbi/tmdl.rs::parse_table_tmdl`): detecta o bloco `calculationGroup` (com `precedence`) e as entradas `calculationItem Nome = <expressão>` (com `ordinal` e `formatStringDefinition`), dentro do parser de tabela existente — nenhuma mudança de assinatura pública.
- **Gravação TMDL** (`src-tauri/src/pbi/pbip_writer.rs::save_pbip_project`): emite `calculationGroup`/`calculationItem` de volta, round-trip coberto por `test_pbip_round_trip_calculation_group_and_roles`.
- **Modelo Rust** (`src-tauri/src/dax/mod.rs`): campo opcional `DaxTableInput::calculation_group` (`DaxCalcGroupInput`/`DaxCalcItemInput`), consumido em `sync_from_payload_with_duckdb` para `DaxModel::calc_groups: Vec<CalcGroupRuntime>` (a coluna de agrupamento é a primeira coluna normal da tabela — convenção do Power BI).
- **Avaliação** (`src-tauri/src/dax/evaluator.rs`): `pick_calc_item`/`eval_calc_item` substituem toda referência `[Medida]` pela expressão do item ativo quando a coluna do grupo tem exatamente um valor filtrado no contexto, com precedência entre vários grupos (maior primeiro) via `CALC_ITEM_GUARD` (um grupo "em expansão" não reaplica a si mesmo em chamadas internas, mas outro grupo ainda ativo pode se aplicar). `SELECTEDMEASURE()`, `SELECTEDMEASURENAME()`, `ISSELECTEDMEASURE()` e `SELECTEDMEASUREFORMATSTRING()` novos em `eval_call`.
- **Sync/payload**: campo novo e opcional (`#[serde(default)]`), sem quebrar `DaxMeasureInput`/`DaxModelSyncPayload`; `DaxTableInput` ganhou o campo e os ~80 construtores de teste foram atualizados mecanicamente (ver relatório da tarefa).
- **Corpus**: 8 casos novos em `tests/dax-corpus/cases/calcgroups_rls.json` sobre o modelo `vendas` (YTD/PY/YoY%, dois grupos com precedência, `ISSELECTEDMEASURE`), derivados à mão a partir das linhas de `models/vendas.json` (ver fontes no arquivo de casos: dax.guide, docs Microsoft "Calculation groups", SQLBI).
- **UI**: `useBiStore.ts`/`PowerBiImportModal.tsx` encaminham `Table.calculationGroup` (populado a partir de `PbiTableMeta.calculationGroup` na importação real de `.pbip`) para o Rust via `pushModelToRustAsync`/`sync_model_to_rust`. **Gap conhecido:** o editor manual de grupos de cálculo da `GovernanceView` (criar/editar pela UI, sem `.pbip`) ainda não cria uma tabela real no modelo e por isso não chega ao Rust — só o caminho de importação de um `.pbip` real está ligado. Fica para a Rodada 2 (quando o motor TS, único lugar onde o editor manual funciona hoje, for removido).

## 2. RLS / papéis (`DaxEngine.applyRlsRoleToFilterContext`, `GovernanceView.tsx`)
| Item | Quem usa | No .pbip real? | Classe |
|---|---|---|---|
| Papéis RLS (`RlsRole`), "visualizar como papel" | `GovernanceView.tsx` (aba RLS): `rlsRoles`, `activeRole`, `setActiveRole`, `activeUser`, `setActiveUser` no store; aplicado em `dataEngine.ts:255-312` via `DaxEngine.getActiveRole()` + `applyRlsRoleToFilterContext` | **Sim** — `definition/roles/<Nome>.tmdl` (`role`/`modelPermission`/`tablePermission`) é TMDL padrão do Power BI; o Rhino do Luis simplesmente não tem papéis definidos | **PORTADO** (v0.12 Frente A2) |

**Correção do inventário anterior:** a observação de que "`rlsRoles` no store não vêm de nenhum `.pbip`" (seed de demonstração) estava correta como fato sobre o Rhino, mas a conclusão de que isso é uma lacuna de paridade exclusiva do Rust — "o filtro de papel só existe no caminho `daxEngine.ts` (TS)" — descrevia corretamente o problema, só não o classificava como "formato .pbip padrão não suportado"; `definition/roles/*.tmdl` é tão padrão quanto `definition/relationships.tmdl`. Esta rodada resolve a lacuna real: hoje, no app desktop (motor Rust), "visualizar como papel" filtra de fato.

**O que foi portado (v0.12 Frente A2):**
- **Leitura TMDL** (`src-tauri/src/pbi/tmdl.rs::parse_role_tmdl`): `role Nome`, `modelPermission: read`, `tablePermission 'Tabela' = <expressão DAX booleana>`; `pbi::pbip::open_pbip_project` varre `definition/roles/*.tmdl` e inclui em `PbiProjectSummary.roles`.
- **Gravação TMDL** (`pbip_writer.rs::save_pbip_project`): escreve `definition/roles/<Nome>.tmdl` a partir de `ExportPbipPayload.roles`; round-trip coberto por `test_pbip_round_trip_calculation_group_and_roles`.
- **Modelo Rust** (`dax/mod.rs`): `DaxModel::roles: Vec<DaxRoleInput>` (definições), `active_roles: Vec<String>` ("visualizar como" — vários papéis unem/OR), `simulated_user: String`. **Não** entram pelo `sync_model_to_rust`/`DaxModelSyncPayload` (evitaria resync do modelo inteiro a cada troca de papel); três comandos Tauri novos: `set_rls_roles`, `set_active_roles`, `set_simulated_user`.
- **Aplicação** (`dax::build_rls_row_masks`, chamado de `build_filter_context`): avalia a expressão DAX booleana de cada `tablePermission` ativo linha a linha (união/OR entre papéis na mesma tabela) e guarda em `FilterContext::rls_row_masks`; `DaxModel::get_visible_row_indices` aplica essa máscara **antes** de qualquer outro filtro e ela se propaga pelos relacionamentos exatamente como um filtro de tabela permanente (mesmo código de propagação fato↔dimensão já existente) — e, por não ser tocada por `ALL`/`REMOVEFILTERS`/`ALLSELECTED` (que só leem `ctx.filters`), o RLS nunca pode ser contornado por DAX, como no Power BI real.
- **`USERPRINCIPALNAME()`/`USERNAME()`** (`evaluator.rs`): retornam `DaxModel::simulated_user` (vazio por padrão).
- **UI**: `useBiStore.ts` (`setActiveRole`/`setActiveUser`) chama os três comandos Tauri acima — toda a `GovernanceView` já passa a filtrar de fato, sem mudar sua própria interface; `PowerBiImportModal.tsx` popula `rlsRoles` a partir de `PbiProjectSummary.roles` ao importar um `.pbip` real; `Ribbon.tsx` (exportar `.pbip`) grava `rlsRoles` de volta.
- **Testes**: Rust (`pbi::tmdl::tests::test_parse_role_tmdl_*`, `pbip_writer::tests::test_pbip_round_trip_calculation_group_and_roles`) e corpus (`rls.*` em `tests/dax-corpus/cases/calcgroups_rls.json`: papel único, dois papéis em união, propagação dimensão→fato, `USERPRINCIPALNAME()` dinâmico).
- **Gap conhecido**: nenhum teste de UI (vitest) dedicado ao fluxo "clicar em um papel na `GovernanceView` → ver os comandos Rust corretos chamados" foi adicionado nesta rodada (ver relatório da tarefa); a lógica dos três `useBiStore` actions foi verificada por leitura de código e pelos testes de Rust/corpus, não por um teste de componente.

## 3. `GENERATESERIES`
| Item | Quem usa | No .pbip real? | Classe |
|---|---|---|---|
| `GENERATESERIES` (parâmetros what-if) | `GovernanceView.tsx` aba "What-if" (`whatIfParameters`) | Não verificado no Rhino (sem parâmetro what-if) | **JÁ EXISTE NO RUST** |

Achado: `GENERATESERIES` **já estava implementado** em
`src-tauri/src/dax/evaluator/table.rs:200-234` (não precisou de porte). O item do contrato
estava desatualizado — corrigido aqui no inventário.

## 4. `NAMEOF` e parâmetros de campo
| Item | Quem usa | No .pbip real? | Classe |
|---|---|---|---|
| `NAMEOF` (`functions/table.ts`, `functions/utility.ts` — duplicada em dois arquivos no TS) | Nenhum componente de UI chama `NAMEOF` diretamente; é uma função DAX de uso geral (parâmetros de campo são `NAMEOF` dentro de uma tabela calculada, sem UI dedicada hoje) | Não (sem tabela de parâmetro de campo no Rhino) | **PORTADO** nesta rodada |

**Porte feito:** `src-tauri/src/dax/evaluator/scalar.rs::eval_nameof` + despacho em
`evaluator.rs` (`"NAMEOF" => scalar::eval_nameof(...)`). Resolve `Expr::TableColRef` →
`"Tabela[Coluna]"` e `Expr::BracketRef` (medida) → `"[Medida]"`, sem avaliar o valor
referenciado (igual ao DAX real). Casos novos no corpus: `scalar.info.nameof.column`,
`scalar.info.nameof.measure` (`tests/dax-corpus/cases/scalar.json`), baseline atualizada.
Não precisou de campo novo em `DaxMeasureInput`/`DaxTableInput`.

**Parâmetros de campo:** não há UI dedicada (sem diálogo "criar parâmetro de campo"); o
recurso de produto que usaria `NAMEOF` nessa forma ainda não existe na interface. Fica
**REMOVER do escopo desta rodada por falta de consumidor** — a função está pronta no Rust
para quando a UI for construída.

## 5. `INFO.*` (`functions/info.ts`, despachado em `expr/evaluator.ts:700`)
| Item | Quem usa | No .pbip real? | Classe |
|---|---|---|---|
| `INFO.TABLES`, `INFO.COLUMNS`, `INFO.MEASURES`, `INFO.RELATIONSHIPS`, `INFO.CALCULATIONGROUPS`, `INFO.PERSPECTIVES`, etc. (DMVs) | `DaxComplianceView.tsx` (catálogo de conformidade, não é funcionalidade de produto para o usuário final) | Não (Rhino não usa `INFO.*`) | **REMOVER** (nenhum, incl. `INFO.PERSPECTIVES`) |

Nenhuma função `INFO.*` existe no Rust hoje. Único consumidor é a própria tela de catálogo de
conformidade (lista o que existe, não é usada para consultas reais de usuário). Como não há
UI de produto nem `.pbip` real usando, e **perspectivas não aparecem em lugar nenhum da UI**
(`grep` por `perspective`/`Perspective` em `src/components` e `src/store` não encontrou nada
fora deste arquivo de inventário), a recomendação é **não portar** nesta rodada. Se uma tela de
metadados/DMV for pedida como funcionalidade de produto, portar então.

## 6. Demais funções TS vs. Rust (dispatch geral)
Comparando os ~230 nomes de função cobertos pelos arquivos de `src/engine/functions/*.ts`
(aggregation, dateTime, filter, info, mathTrig, parentChild, relationships, security,
table, text, timeIntelligence, utility, visualCalculations, windowAndRanking) com
`functions.rs`/`evaluator.rs`/`evaluator/*.rs`:

- A grande maioria (agregação, texto, matemática, lógica, data/hora, janela/ranking,
  parent-child `PATH*`, relacionamentos, filtro) **já existe no Rust** — confirmado por
  `grep` cruzado função a função; nenhuma lacuna de UI encontrada nesse grupo.
- `security.ts` (`USERNAME`, `USEROBJECTID`, `CUSTOMDATA`, `USERCULTURE`,
  `USERPRINCIPALNAME`): sem UI que leia essas funções fora de RLS dinâmica (que depende do
  item 2, não portado) — **REMOVER do escopo desta rodada**, revisitar junto com RLS.
- `utility.ts` (`COLUMNSTATISTICS`, `DEPENDON`, `EVALUATEANDLOG`, `EXTERNALMEASURE`,
  `FILTERCLUSTER`, `GROUPCROSSAPPLY*`, `HASH`, `KEYWORDMATCH`, `SAMPLEAXISWITHLOCALMINMAX`,
  `SAMPLECARTESIANPOINTSBYCOVER`, `SHADOWCLUSTER`, `TABLEOF`, `TOCSV`, `TOJSON`): funções
  experimentais/novas do DAX sem nenhum consumidor de UI e sem uso no Rhino — **REMOVER**.
- `financial.ts`, `statistical.ts`: arquivos vazios no TS (placeholders) — nada a portar.

## 7. Recursos de modelo (`dataEngine.ts` / `daxEngine.ts`)
| Recurso | Status |
|---|---|
| Tabelas de data automáticas (`DateTableTemplate_*`, `LocalDateTable_*`) | **JÁ EXISTE NO RUST** — `pbi/m_loader.rs`/`pbi/mod.rs`/`pbi/pbip.rs` já tratam essas tabelas na importação; Rhino as usa e abre corretamente hoje. |
| Grupos de cálculo | PORTAR, não feito (§1) |
| RLS/papéis | PORTAR, não feito (§2) |
| Parâmetros de campo | REMOVER por falta de UI consumidora (§4) |
| Perspectivas | REMOVER (§5) |

## Resumo por classe (contagem de itens, não de funções individuais dentro de um item)
- **JÁ EXISTE NO RUST**: 3 (GENERATESERIES, tabelas de data automáticas, grosso das ~230
  funções escalares/tabulares do TS — agregação/texto/matemática/data/janela/parent-child/filtro).
- **PORTADO nesta rodada**: 1 (NAMEOF, com 2 casos novos no corpus).
- **PORTADO na v0.12 Frente A2**: 2 (grupos de cálculo, RLS/papéis — ver §1/§2).
- **REMOVER (sem consumidor de UI e sem uso no `.pbip` real)**: 4 grupos (`INFO.*` incl.
  perspectivas, parâmetros de campo, `security.ts` dinâmico, `utility.ts` experimentais).

## Risco de merge com as Frentes B e C (v0.12 Frente A, histórico)
- Toquei apenas `src-tauri/src/dax/evaluator.rs` (1 linha de despacho) e
  `src-tauri/src/dax/evaluator/scalar.rs` (função nova). Não toquei
  `query_planner.rs`, `pushdown/**` (Frente B) nem `etl/**`/`src/components/query/**`
  (Frente C).
- Os itens pendentes (grupos de cálculo, RLS) exigiriam tocar `evaluator.rs`/`evaluator/*.rs`
  de forma mais ampla (contexto de medida ativa, filtro de papel). Recomendo fazer isso **depois**
  que a Frente B mesclar o trabalho dela em agrupamento, para reduzir conflito de merge.

## v0.12 Frente A2 (grupos de cálculo e RLS): território tocado
Feito a partir de `feat/v0.12-round1` (depois da Frente B já mesclada), reduzindo o risco de
conflito mencionado acima. Território: `src-tauri/src/pbi/tmdl.rs` (parser), `pbip.rs` (leitura
de `definition/roles/`), `pbip_writer.rs` (gravação), `src-tauri/src/dax/mod.rs` (structs +
`build_filter_context`/`get_visible_row_indices`), `src-tauri/src/dax/evaluator.rs` (substituição
de grupos de cálculo + funções novas), `src-tauri/src/lib.rs` (3 comandos Tauri), e no frontend
`src/bridge/tauriBridge.ts`, `src/store/useBiStore.ts`, `src/components/modals/PowerBiImportModal.tsx`,
`src/components/layout/Ribbon.tsx`, `src/types/bi.ts`. Não toquei `matrix_columns.rs` nem
`src/components/report/**` (frente paralela desta rodada), nem `query_planner.rs`/`pushdown/**`.
