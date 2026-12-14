# Roadmap do VetroBI

Este documento descreve a evolução planejada para o **VetroBI**, uma aplicação desktop nativa para Linux construída com **Tauri v2 + Rust + DuckDB + React/TypeScript + Apache ECharts**, focada em produtividade e compatibilidade com projetos do Power BI (`.pbip` / `.pbix`).

> **Política de Versionamento (Pré-1.0):** Enquanto o app evolui até a estabilidade plena de produção, seguimos versionamento incremental em `0.x.0` (`0.8.0`, `0.9.0`, `0.10.0`, `0.11.0`, `0.12.0`, `0.13.0`...), reservando a `v1.0.0` apenas para quando o conjunto completo de recursos estiver consolidado, testado em alta escala e estável.

---

## `v0.2.0` — Fundação Nativa & Primeiro Projeto `.pbip` (Concluído)
- [x] Shell nativo Linux com Tauri v2 e **DuckDB** embarcado em memória para ingestão de CSV/XLSX.
- [x] Parser nativo em Rust para projetos `.pbip` (TMDL + PBIR) e `.pbix` (layout UTF-16LE e esquema).
- [x] Engine **DAX nativa em Rust** com suporte a `CALCULATE`, `SWITCH`, `VAR`/`RETURN`, medidas encadeadas e propagação de filtros via relacionamentos.
- [x] Suporte inicial a visuais (cartões, cartões múltiplos, gráficos de colunas/barras/linhas/pizza/rosca/funil/cascata/treemap, matriz e segmentador).
- [x] Correção de resolução de campos PBIR renomeados (`field.*.Property`), aceleração por GPU no WebKitGTK Linux e otimizações de fluidez na interface.

---

## `v0.3.0` — Fidelidade Visual & Compatibilidade de Relatórios PBIR (Concluído)
Foco em deixar os relatórios importados do Power BI o mais fiéis possível visualmente:
- [x] **Cartões & Formatação Avançada:** respeitar `columnCount` / orientação do `cardVisual` (ex.: 3 colunas lado a lado), opção de unidades compactas (`Mil`, `Mi`, `Bi`) e coloração opcional por sinal positivo/negativo.
- [x] **Gráficos mais fiéis ao Power BI:**
  - **Rosca/Pizza:** rótulos com valor + `%` e total formatado exibido no centro da rosca.
  - **Funil:** escala legível para estágios finais (`minSize`), exibição de `100%` no topo e taxa de conversão no rodapé.
  - **Cascata:** variações positivas/negativas cruzando zero, linhas conectoras e coluna `Total` final.
- [x] **Segmentadores & Filtros PBIR:** suporte ao modo **blocos/botões (`tiles`)** para `advancedSlicerVisual` além de lista suspensa, e importação de `filterConfig` básicos (`In`) em nível de página e visual.
- [x] **Elementos de Layout:** suporte a `textbox` e `actionButton` (`Back` / navegação entre páginas).

---

## `v0.4.0` — Motor DAX & QueryPlanner Nativo em Rust + DuckDB (Concluído)
Foco em escalar consultas para o backend Rust nativo e melhorar a análise hierárquica:
- [x] **QueryPlanner Nativo em Rust (`query_visual_native`):** execução de consultas por visual (cartões, multi-cards, segmentadores, gráficos agrupados e matrizes) diretamente sobre o `DaxModel` em Rust com fallback automático.
- [x] **Expansão de Funções DAX em Rust:** Time Intelligence (`TOTALYTD`, `TOTALMTD`, `DATESYTD`, `DATESMTD`, `PREVIOUSYEAR`, `NEXTMONTH`, `NEXTYEAR`, `PREVIOUSQUARTER`), `RANKX` e escalares (`INT`, `SQRT`, `POWER`).
- [x] **Hierarquia Expansível na Matriz:** expansão/recolhimento em 2 níveis de linha diretamente no visual de Matriz (com seletor de sub-linha no painel de Visualizações).
- [x] **Performance Analyzer Real:** telemetria do tempo de execução das consultas nativas em Rust registrada automaticamente na aba de Governança.

---

## `v0.5.0` — Atualização Real de Fontes, Mapeamento de Tabelas & Conectores Nativos (Concluído)
Foco em substituir a VM no fluxo diário de atualização e gerenciamento de dados:
- [x] **Atualização Real (`Atualizar Dados`):** recarregamento direto dos arquivos vinculados (`.xlsx`, `.csv`, `.parquet`, `.json`, REST e `.pbip`) preservando páginas, visuais, medidas, filtros e relacionamentos.
- [x] **Mapeamento, Substituição & Renomeação de Tabelas:** vincular qualquer aba do Excel (ex.: aba `Fato` → tabela `fLançamentos`), substituir dados de tabelas existentes sem quebrar o relatório e renomear tabelas atualizando automaticamente fórmulas DAX, relacionamentos, visuais e filtros.
- [x] **Remapeamento Windows → Linux & Power Query (M):** resolução inteligente de caminhos vindos do Windows (`C:\Users\...`, subpastas locais) e suporte a `Table.RemoveColumns`, `Table.SelectColumns`, `Table.RenameColumns` e `Table.SelectRows`.
- [x] **Conectores Nativos DuckDB:** suporte embutido para **Parquet**, **JSON** e ingestão direta de **API REST (JSON)**.

---

## `v0.6.0` — Edição Profissional, Round-Trip `.pbip` & Biblioteca DAX Completa (Concluído)
- [x] **Motor DAX Nativo Expandido (+110 funções alinhadas à especificação pública DAX):** funções matemáticas/trigonométricas, texto (`FORMAT`, `MID`, `TRIM`, `FIND`, `SEARCH`, `SUBSTITUTE`, `CONTAINSSTRING`), data/hora (`DATE`, `EDATE`, `EOMONTH`, `DATEDIFF`, `NETWORKDAYS`, `WEEKDAY`, `WEEKNUM`, `QUARTER`), estatísticas/iteradores (`MEDIAN`, `PERCENTILE.*`, `STDEV.*`, `VAR.*`, `PRODUCT`, `GEOMEAN`, `CONCATENATEX`, `COUNTBLANK`), tabela/relacionamento (`VALUES`, `DISTINCT`, `TOPN`, `ALLSELECTED`, `LOOKUPVALUE`, `USERELATIONSHIP`, `CROSSFILTER`), informação (`ISFILTERED`, `ISCROSSFILTERED`, `HASONEFILTER`, `ISINSCOPE`), financeiras (`PMT`, `PV`, `FV`, `NPER`) e Time Intelligence completo (`TOTALQTD`, `DATESQTD`, `PARALLELPERIOD`, `DATESBETWEEN`, `DATESINPERIOD`, `STARTOF*`/`ENDOF*`, `FIRSTDATE`/`LASTDATE`, `OPENINGBALANCE*`/`CLOSINGBALANCE*`).
- [x] **Edição Profissional no Canvas:** histórico **Undo / Redo** (`Ctrl+Z` / `Ctrl+Y` / Ribbon), **seleção múltipla** (`Shift`/`Ctrl` + clique, arraste em grupo, nudge com setas, `Delete` e barra flutuante de alinhamento/distribuição) e **Smart Snap Guides** a 60fps.
- [x] **Round-Trip `.pbip` & Extração `.pbix` Aprimorada:** exportação preservando scripts Power Query (M), colunas de cartões múltiplos, `advancedSlicerVisual` (`tiles`), `textbox`, `actionButton`, títulos, `filterConfig` em páginas/visuais e temas (`VetroTheme.json`), além de extração multi-query do `DataMashup` em `.pbix`.

---

## `v0.7.0` — Empacotamento Linux, Auto-Updater, Tela Inicial & 98% DAX (Concluído)
- [x] **GitHub Actions CI/CD:** pipeline de validação automática (`ci.yml`) e geração de releases Linux **AppImage**, **`.deb`**, **`.rpm`** com checksums **SHA-256** (`release.yml`), além de manifestos para **AUR (`vetrobi-bin`)** e **Flatpak**.
- [x] **Atualizador Automático Integrado no App (`updater.rs` + `UpdateModal`):** verificação automática via GitHub Releases, download seguro com validação SHA-256, atualização atômica in-place para **AppImage** e download direto para `.deb`/`.rpm`.
- [x] **Tela Inicial (`WelcomeScreen`) & Navegação:** inicialização com hub de projetos recentes, retomada da última sessão salva e abertura direta de `.pbip`, `.pbix` ou `.insight` (sem forçar template), além de pan livre no canvas e modelo com botão do meio (scroll pressionado) e atalho `Esc` no Modo Apresentação.
- [x] **Conformidade DAX 98% (474/484) & Motor Rust Expandido:** migração para Rust de `TREATAS`, `CONTAINSROW`, `GENERATESERIES`, `FIRSTNONBLANK`/`LASTNONBLANK`, `COALESCE`, `CONVERT`, família `IS*`, bit-shifts, combinatória/trigonometria, financeiro avançado (`NPV`, `IPMT`, `PPMT`, `SLN`, `SYD`, `DB`, `DDB`, `EFFECT`, `NOMINAL`, `RATE`) e `PATH*`, além de expansão das DMVs `INFO.*` no catálogo.
- [x] **Documentação & Comunidade:** [matriz de compatibilidade](./docs/COMPATIBILITY.md) e [guia de contribuição](./CONTRIBUTING.md).

---

## `v0.8.0` — Conectores Nativos de Banco de Dados (via DuckDB) & Credenciais Seguras (Concluído)
- [x] Conectores nativos reais em DuckDB para **PostgreSQL**, **SQLite**, **MySQL/MariaDB**, arquivos **`.duckdb`** e **Parquet particionado / HTTP / S3** (sem depender de gateway externo). Implementado via `ATTACH ... (TYPE POSTGRES/SQLITE/MYSQL, READ_ONLY)` e `read_parquet(..., hive_partitioning=true)` com `INSTALL`/`LOAD` das extensões `postgres`/`sqlite`/`mysql`/`httpfs`. **Testado de ponta a ponta** contra um `.duckdb` real (100% offline) e um `.sqlite` real criado neste ambiente (extensão baixada via rede). **PostgreSQL 16 e MariaDB 11 testados contra servidores reais** (containers locais e serviços do CI), incluindo senhas com aspas e espaços, que ficam num `TEMPORARY SECRET` do DuckDB e nunca na connection string. Parquet/S3 remoto ainda não foi exercitado contra um bucket real.
- [x] Navegador visual de schemas e tabelas com editor SQL nativo e pré-visualização antes da carga. Comandos Rust: `db_connect`, `db_list_schemas`, `db_list_tables`, `db_preview_table`, `db_query_preview`, `db_import_table`, `db_disconnect`. UI: nova aba "PostgreSQL / MySQL / SQLite / DuckDB" no `DataSourceModal`, substituindo o antigo conector simulado (`postgresMockAdapter`, que permanece só com seus próprios testes, fora dos caminhos de produção). A navegação/formulário em si não tem teste de UI automatizado (sem GUI no ambiente); a lógica (construção de config, validação, mapeamento) é testada em `src/adapters/dbConnector.ts`.
- [x] Integração com o botão **Atualizar Dados** para recarregar diretamente a partir do banco conectado: tabelas de origem `db` guardam um `TableSourceConfig.db` (tipo do conector, config sem senha, `credentialKey`, tabela/SQL de origem) e o refresh chama `db_refresh_import`, que reconecta buscando a senha no keyring.
- [x] Armazenamento seguro de credenciais utilizando o chaveiro nativo do Linux (`Secret Service` / crate `keyring` v3), evitando senhas em texto puro em arquivos `.insight` ou `.pbip`. Camada abstraída por um trait (`CredentialStore`) testável com um fake em memória (o Secret Service real não está disponível em CI/sandboxes — há um teste `#[ignore]` documentando isso). A chave de API do Gemini (antes em `localStorage`) também migra para o keyring sob Tauri, com fallback de navegador preservado.

---

### Também na `v0.8.0`
- [x] **Atualizador assinado (Ed25519)** + allowlist de URL + pacote certo por tipo de instalação; **CSP** ativa.
- [x] **Corpus de conformidade DAX** (368 casos, oráculos em Python, catraca no CI) substituindo o "98%" do catálogo: Rust **364/368**.
- [x] **Motor Rust 2.0 — etapa 1:** valores tipados (Integer/Decimal/Currency/DateTime), chaves de filtro tipadas, tipos de coluna no sync; ~3,2× mais rápido (200 mil linhas). Funções de tabela (`SUMMARIZE`, `ADDCOLUMNS`, `SELECTCOLUMNS`, `CALCULATETABLE`, `UNION`…), `EARLIER`, `XNPV`/`XIRR` em Rust.

---

## `v0.9.0` — Power Query Visual (ETL) & Round-Trip Real de Scripts `M` (Concluído)
- [x] Editor ETL visual passo a passo com preview em tempo real: **Alterar Tipo**, **Filtrar Linhas**, **Dividir/Mesclar Colunas**, **Substituir Valores**, **Preencher Abaixo/Acima**, **Unpivot / Pivot**, **Agrupar Por (`GroupBy`)**, **Coluna Condicional/Personalizada**, **Mesclar (`Merge/Join`)** e **Acrescentar (`Append`)**.
- [x] Geração e leitura bidirecional (round-trip) dos scripts **Power Query (`M`)** correspondentes na importação e exportação de projetos `.pbip`.

### Também na `v0.9.0`
- [x] **Motor Rust 2.0 — etapa 2 (parcial):** o modelo DAX lê as tabelas direto do DuckDB (sem o limite de 5.000 linhas da prévia; 1M linhas em ~0,13 s). O armazenamento colunar com dicionário continua planejado.
- [x] Ordenação de visuais ("Classificar por", cabeçalhos de tabela/matriz, gráficos, segmentações e cartões de filtro), salva no projeto e no `.pbip`.
- [x] Pendente para a `v0.11.0`: tabela comum, dispersão e Cálculos Visuais ainda calculam sobre a prévia de 5.000 linhas (com aviso no visual).

---

## `v0.10.0` — Fidelidade Avançada de Relatórios & Interatividade Profissional (Concluído)
- [x] **Formatação Condicional** em Tabelas, Matrizes, Cartões e Barras (regras, gradientes por medida DAX e barras de dados).
- [x] **Bookmarks (Indicadores)** e botões de ação vinculados a Bookmarks para alternar estado de visuais, filtros e páginas com 1 clique.
- [x] **Report Page Tooltips** (páginas configuradas como tooltip dinâmico ao passar o cursor nos gráficos).
- [x] **Slicers Avançados:** filtro de intervalo de datas (*Between* / *Relative Date*), busca interna nos itens e **Sincronização de Slicers** entre páginas.
- [x] **Drill-Down hierárquico em gráficos** (ex.: Ano → Trimestre → Mês → Dia) e suporte a **3+ níveis expansíveis na Matriz**.
- [x] **Painéis recolhíveis** (Filtros, Visualizações, Dados): recolher/expandir cada painel para maximizar o canvas em telas pequenas, com o estado lembrado por usuário (pedido no teste em notebook, `v0.9.1`).
- [x] **Windows:** um único `.msi` (pt-BR; o WiX não gera MSI multilíngue) e escolha determinística do instalador no updater.
- [x] **FilterContext 2.0 no motor Rust:** filtros de tupla, `ALLSELECTED` real, `KEEPFILTERS` sobre tabelas e membro em branco (corpus 383/383).
- [x] Pendente para a `v0.11.0` (concluído na `v0.11.0`; Windows foi para a `v0.16.0`): níveis nas colunas da matriz, filtro cruzado a partir de níveis de data drillados, teste de atualização via `msiexec` e assinatura de código no Windows.

---

## `v0.11.0` — Escalabilidade Real (1M–10M+ linhas): Persistência Colunar & SQL Pushdown (Concluído)

> **Diretriz técnica (`Rust-first`):** o motor em TypeScript (`src/engine/`) foi removido na `v0.12.0` — todas as funcionalidades novas são implementadas nativamente em Rust com testes automatizados e casos no corpus DAX.

- [x] Formato de projeto colunar comprimido (cache local DuckDB/Parquet ao lado dos metadados) para abrir milhões de linhas em menos de 1 segundo com baixo consumo de RAM.
- [x] **Pushdown para DuckDB SQL** em agregações, joins e filtros pesados antes da camada DAX.
- [x] **Tabelas Calculadas e Colunas Calculadas** (`CALENDAR`, `SUMMARIZE`, `ADDCOLUMNS`, `UNION`) executadas nativamente em Rust.
- [x] Migração para Rust das funções avançadas de tabela e janela (`CALENDAR`, `CALENDARAUTO`, `SUMMARIZECOLUMNS`, `WINDOW`, `OFFSET`, `INDEX`, `RANK`, `ROWNUMBER`, `CALCULATETABLE`).
- [x] **Pendências da `v0.10.0`:** níveis nas **colunas** da matriz, filtro cruzado a partir de níveis de data drillados (Ano/Trimestre/Mês), tradução (EN/ES) dos painéis de Indicadores e Dicas de página.
- [x] **`CALENDARAUTO` ignorando tabelas e colunas calculadas**, como manda a especificação.
- [x] **Desempenho das funções de janela:** cache da partição ordenada para OFFSET, INDEX, WINDOW e RANK dentro de iteradores.
- [x] **Atalhos de teclado** (Ctrl+S, F5, copiar/colar/duplicar visual, Ctrl+/ e outros) e **DAX Query View no Rust** (formatos do modelo, posição do erro, snippets executáveis).
- [x] Migração para Rust de tabela comum, dispersão, Cálculos Visuais, DAX Query View e validação de medidas (o app desktop calcula 100% em Rust).
- Pendências levadas para a `v0.12.0`: cobertura de testes, paridade de agrupamento ("(Em branco)" e maiúsculas), remoção do motor TypeScript. Windows (assinatura e teste do `msiexec`) foi para a `v0.16.0`.

### `v0.11.1` — Correções no Power Query
- [x] **Mesclar Colunas** com colunas não-texto (`Text.Combine` + `Text.From`, igual ao Power BI), respeitando a ordem de seleção.
- [x] **Engrenagem das Etapas Aplicadas** abre o diálogo preenchido e edita a mesma etapa (personalizada, condicional, mesclar, dividir, substituir, filtrar, tipo).
- [x] Nomes únicos de etapa e de coluna no `.pbip` importado e mensagens de erro de colunas personalizadas que sugerem a fórmula certa.
- [x] Primeira atualização automática com o nome VetroBI.

---

## `v0.12.0` — Fundação Limpa & Paridade (motor único em Rust) (Concluído)

> **Diretriz:** limpeza antes de novas funcionalidades. O VetroBI passa a ser **somente desktop**: o modo navegador e o motor TypeScript saem. (Um visualizador web somente leitura de relatórios pode ser avaliado depois da `v1.0`.) Plano detalhado em `docs/V012.md`.

- [x] **Inventário do que só existe no motor TS** e porte para Rust antes de apagar: grupos de cálculo (`SELECTEDMEASURE`), parâmetros de campo (`NAMEOF`), papéis/RLS (visualizar como papel), `GENERATESERIES` (parâmetros what-if) e o que mais o inventário achar.
- [x] **Remover o motor TypeScript** (`src/engine/expr`, `functions`, `dataEngine`, `daxEngine`, `query/planner`, `etlEngine`, `duckdbEngine`; cerca de 30 mil linhas) e o modo navegador. Utilitários que não são motor (`formatter`, `canvasPresets`, `drill`, `visualSort`, `conditionalFormat`, `migrations`, `storage`, `intellisense`, catálogo DAX) vão para `src/lib`; a ponte `nativeDax` vai para `src/bridge`. `src/engine/` deixou de existir; fora do Tauri o app mostra uma tela "aplicativo desktop" em vez de computar localmente (saiu também o motor ETL de fallback do navegador em `etlClient.ts`).
- [x] **Corpus DAX somente Rust:** o harness TS e a coluna "TypeScript (legado)" de `DAX_CONFORMANCE.md` saem.
- [x] **Dividir arquivos gigantes:** `useBiStore.ts` (3,5 mil linhas) em slices (modelo, relatório, Power Query, UI, histórico); `VisualCard.tsx` (2,5 mil) em um componente por tipo de visual; `query_planner.rs` e `etl/sql.rs` por responsabilidade.
- [x] **Paridade de agrupamento com o Power BI:** linhas do fato sem correspondência na dimensão aparecem como "(Em branco)"; agrupamento de texto sem diferenciar maiúsculas ("a" e "A" no mesmo grupo), no motor e no pushdown.
- [x] **Power Query:** engrenagem preenchida também em Agrupar, Mesclar Consultas e Coluna de Índice; nomes únicos de etapa e coluna no parser M em Rust (`etl_from_m`), não só no frontend.
- [x] **Matriz:** subtotal liga/desliga por nível (linhas e colunas). A coluna de subtotal ao lado dos filhos expandidos nos níveis de coluna fica para a `v0.13.0`.
- [x] **Autocomplete de snippets** ligado ao editor de fórmulas de medida.
- [x] **Qualidade:** zero avisos em `cargo clippy --all-targets` e `tsc --strict` (confirmado; o projeto não usa eslint). Nova medição de cobertura: **76,51% das funções / 82,04% das linhas** (de 75,63%/81,15%), sem chegar à meta de 85% — ver `docs/TEST_COVERAGE.md` pelos módulos que faltam e o porquê. `docs/COMPATIBILITY.md` revisado contra o estado real (matriz com N níveis, grupos de cálculo/RLS/`NAMEOF` em Rust, só um relacionamento ativo por par, exportação `.insight`/`.pbip`).

---

## `v0.13.0` — Produtividade no Desktop & CLI (Concluído)

> **Prioridade 1, a partir do uso real:** a tela de relacionamentos é bem mais confusa que a do Power BI, e o que ela faz automaticamente às vezes atrapalha mais do que ajuda. Regra da nova tela: **nada muda em silêncio**. O app pode sugerir, mas quem decide é o usuário.

- [x] **Editor de relacionamentos no padrão do Power BI:**
  - **Diálogo de criar e editar:** as duas tabelas lado a lado, com prévia das primeiras linhas e a coluna escolhida por clique; cardinalidade (N:1, 1:1, 1:N, N:N), direção do filtro cruzado (Única ou Ambas) e a opção "Tornar este relacionamento ativo".
  - **Cardinalidade validada contra os dados:** uma escolha que os dados contradizem (o lado "1" com valores repetidos) é recusada com uma explicação, em vez de o motor inverter sem avisar. A sugestão automática aparece como sugestão, com o motivo ("valores únicos em X").
  - **Diagrama com linhas entre as tabelas:** "1" e "*" nas pontas, uma seta no **sentido real do filtro** (dupla quando for Ambas) e linha tracejada para o inativo. Arrastar uma coluna até outra cria o relacionamento, e um duplo clique na linha abre a edição.
  - **Lista de relacionamentos clara:** cada item diz quem filtra quem, por exemplo "dCalendario filtra fAberturas", e avisa quando uma tabela de calendário ou dimensão não filtra a fato, com a correção sugerida.
  - **"Auto Detectar Relações"** mostra uma prévia do que vai criar, com cardinalidade e direção, e só aplica o que o usuário confirmar.
  - **Ativar ou desativar** pede confirmação e mostra qual relacionamento vai ficar inativo no lugar.
  - O que entra já na `v0.12.1`: validação da cardinalidade, aviso de relacionamento inválido, sentido do filtro na lista, 1:1 filtrando nos dois sentidos e a correção do Atualizar infinito depois de editar um relacionamento.
- [x] **Associação de arquivos:** abrir `.pbip`, `.pbix` e `.insight` com duplo clique (Linux e Windows).
- [x] **Paleta de comandos (`Ctrl+K`)** para páginas, medidas, tabelas, visuais e ações. **Múltiplas janelas** foi para a `v0.14.0`: o estado do motor Rust é global no processo e precisa ser separado por janela antes (plano em `docs/V013.md`).
- [x] **Exportação:** PDF multipágina em alta resolução, PNG por visual, CSV/Excel dos dados (filtrados) de qualquer visual. O PDF exige a interface (a CLI não renderiza páginas sem janela).
- [x] **CLI headless:** `vetrobi refresh`, `vetrobi export` (CSV/XLSX de tabela) e `vetrobi query` para automação via cron/servidor.
- [x] **Matriz:** coluna de subtotal ao lado dos filhos expandidos nos níveis de coluna.
- [x] **Qualidade:** busca do `VisualCard` extraída para `useVisualData` (1.317 → 986 linhas) e `dax/mod.rs` dividido em módulos (2.294 → 753).
- [x] **UDFs (funções DAX definidas pelo usuário, `DEFINE FUNCTION`) no motor Rust:** chamadas em medidas, colunas e na DAX Query View, parâmetros `VAL`/`EXPR`, recursão recusada com erro claro, leitura e gravação de `functions.tmdl`.

---

## `v0.14.0` — Escala 2
- [ ] **Múltiplas janelas** com o estado do motor (modelo DAX e DuckDB) separado por janela, para abrir dois projetos ao mesmo tempo. Plano em `docs/V013.md`.
- [ ] **Exportar dados da matriz com todos os níveis** (hoje sai como tabela plana).
- [ ] **Pushdown** também em matriz, múltiplos eixos, partes de data (Ano/Trimestre/Mês) e medidas compostas, sempre com teste diferencial contra o motor DAX.
- [ ] **Caminho rápido do motor** para modelos estrela com vários relacionamentos (hoje só um).
- [ ] **Carga em lotes Arrow** com memória limitada (a carga Arrow inteira gastou +38% de pico de RAM) e orçamento de memória para 10M+ linhas no motor DAX (hoje ~1,6 GB).

---

## `v0.15.0` — IA Local
- [ ] **Ollama (100% local) + BYOK:** gerar e explicar medidas DAX e diagnosticar modelos sem enviar dados para a nuvem.

---

## `v0.16.0` — Hardening & Canais Oficiais (Pré-1.0)
- [ ] **Testes E2E** cobrindo importação `.pbip`/`.pbix`, atualização de dados, filtros, temas claro/escuro e exportação.
- [ ] **Benchmarks** públicos e reproduzíveis (10k, 100k, 1M, 10M linhas) e revisão completa da localização (`EN`, `PT`, `ES`).
- [ ] Publicação no **Flathub** e no **AUR (`vetrobi-bin`)**, com atualização automática no pipeline de release.
- [ ] **Windows:** assinatura de código (depende de certificado) e teste de atualização via `msiexec`.

---

## `v1.0.0` — Release Estável (Production-Ready)
- [ ] Formato de projeto estável, paridade consolidada para uso diário em produção e ciclo de manutenção sem mudanças que quebrem compatibilidade.
- [ ] Depois da `v1.0`, avaliar um **visualizador web somente leitura** de relatórios.
