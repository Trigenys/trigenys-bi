//! v0.11 Rodada 2, Frente I: N níveis nas COLUNAS da matriz hierárquica.
//!
//! Paridade com a matriz do Power BI Desktop: a árvore de colunas é construída
//! UMA VEZ a partir do contexto base (igual à legenda de hoje, que já é um caso
//! particular de 1 nível), e cada nó — folha ou subtotal recolhido — carrega o
//! "caminho de filtros" (`ColumnLeafPath`) para chegar até ele. Para cada linha
//! (em qualquer profundidade, incluindo subtotais de linha), os valores visíveis
//! são a medida avaliada no contexto da linha INTERSECTADO com esse caminho —
//! nunca a soma dos filhos, dos dois lados (linha e coluna). A interseção
//! subtotal de linha × subtotal de coluna sai de brinde: é só mais um par
//! (contexto de linha, caminho de coluna) avaliado da mesma forma.
use super::query_planner::{
    collect_groups, eval_field_opt, relationship_orphans_exist, LevelGroup, NativeGroupLevel, NativeMatrixNode, NativeVisualQueryRequest,
    NativeVisualQueryResult,
};
use crate::dax::{DaxModel, FilterContext, ValueKey};
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use std::collections::HashSet;

/// Rótulo interno (pré-i18n) do membro em branco sintetizado — mesma string
/// usada por `query_planner::collect_sorted_entries` para o caminho sem
/// matriz, assim o front-end (que já reconhece "Sem dados" como o bucket do
/// membro em branco) não precisa diferenciar a origem.
const BLANK_BUCKET_LABEL: &str = "Sem dados";

/// v0.12 Frente B deixou o `collect_groups` genérico (usado por linhas E
/// colunas da matriz, via `build_tree`/`row_context_for_path` aqui e por
/// `build_matrix_nodes` em `query_planner.rs`) sem a mesma sintetização de
/// bucket "Sem dados" que `collect_sorted_entries` já tem — porque a
/// dimensão em si nunca tem uma linha com chave BLANK quando o problema é um
/// FK órfão (a linha órfã mora no FATO, não na dimensão: `collect_groups`
/// itera as linhas da dimensão, então nunca "vê" o órfão). Mesmo fix de
/// `collect_sorted_entries`, reaplicado aqui: se depois de agrupar não há
/// nenhum grupo cuja chave seja BLANK, mas o membro em branco da dimensão
/// está visível em `ctx` E existe pelo menos um órfão de relacionamento para
/// essa tabela, sintetiza o grupo (chave `null`, todas as linhas cujo valor é
/// BLANK — real ou órfão, via `FilterContext`/`get_visible_row_indices`).
/// Não se aplica a `date_part` (hierarquia de data): um órfão nunca tem uma
/// parte de data "em branco" própria para agrupar por.
fn collect_groups_with_blank(
    model: &DaxModel,
    req: &NativeVisualQueryRequest,
    ctx: &FilterContext,
    level: &NativeGroupLevel,
) -> (String, String, Vec<LevelGroup>) {
    let (tbl, col, mut groups) = collect_groups(model, req, ctx, level);
    if level.date_part.is_some() {
        return (tbl, col, groups);
    }
    let has_blank = groups.iter().any(|g| g.allowed.contains(&ValueKey::Blank));
    if !has_blank && model.blank_member_visible(&tbl.to_lowercase(), ctx) && relationship_orphans_exist(model, ctx, &tbl) {
        let mut allowed = HashSet::new();
        allowed.insert(ValueKey::Blank);
        groups.push(LevelGroup {
            key: JsonValue::Null,
            label: BLANK_BUCKET_LABEL.to_string(),
            allowed,
        });
    }
    (tbl, col, groups)
}

/// Um nó da árvore de colunas (cabeçalho). `value` é o subtotal do nível (ou o
/// valor da coluna-folha), avaliado no contexto BASE (sem filtro de linha) —
/// o "Total geral" dessa coluna/subtotal, que vira a linha de totais da matriz.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeMatrixColumnNode {
    pub key: JsonValue,
    pub label: String,
    pub has_children: bool,
    pub expanded: bool,
    pub value: Option<f64>,
    /// v0.13 Rodada 2, Frente F: `true` quando este grupo está expandido E o
    /// subtotal de coluna deste nível está ligado (`column_subtotal_on`) —
    /// o front-end desenha uma coluna extra "Total <grupo>" depois dos
    /// filhos, alinhada com o valor extra que `build_tree`/`flatten_values`
    /// já colocam em `rows[].values`/`columnTotals` (ver `leaves_out`).
    #[serde(default)]
    pub show_subtotal: bool,
    pub children: Vec<NativeMatrixColumnNode>,
}

/// Um passo de filtro (tabela, coluna, valores permitidos) para alcançar uma
/// coluna VISÍVEL (folha de verdade, ou um nível intermediário recolhido, que
/// nesse caso age como folha). A lista inteira intersectada no contexto de
/// qualquer linha dá o valor daquela célula.
#[derive(Clone)]
struct ColumnLeafPath {
    steps: Vec<(String, String, HashSet<ValueKey>)>,
}

fn is_column_expanded(req: &NativeVisualQueryRequest, path: &[JsonValue]) -> bool {
    if req.matrix_column_collapsed.iter().any(|p| p.as_slice() == path) {
        return false;
    }
    if req.matrix_column_expanded.iter().any(|p| p.as_slice() == path) {
        return true;
    }
    path.len().saturating_sub(1) < req.matrix_column_expand_depth
}

/// v0.13 Rodada 2, Frente F: subtotal de coluna ligado para este NÍVEL —
/// combina o liga/desliga geral (`matrixFormat.columnSubtotalsEnabled`) com
/// o liga/desliga por nível (`matrixFormat.columnSubtotals[depth]`, padrão
/// ligado quando o nível não tem entrada no vetor), mesmo princípio de
/// `rowSubtotalsOn` no front-end (`HierarchicalMatrix.tsx`).
fn column_subtotal_on(req: &NativeVisualQueryRequest, depth: usize) -> bool {
    req.matrix_column_subtotals_enabled && req.matrix_column_subtotals.get(depth).copied().unwrap_or(true)
}

/// Constrói a árvore de colunas a partir do contexto base, achatando (DFS) as
/// colunas VISÍVEIS em `leaves_out` — na mesma ordem em que `value` aparece na
/// árvore, para ficar alinhado com `rows[].values` depois.
#[allow(clippy::too_many_arguments)]
fn build_tree(
    model: &DaxModel,
    req: &NativeVisualQueryRequest,
    base_ctx: &FilterContext,
    agg: &str,
    primary_field: &str,
    depth: usize,
    path: &mut Vec<JsonValue>,
    steps: &mut Vec<(String, String, HashSet<ValueKey>)>,
    leaves_out: &mut Vec<ColumnLeafPath>,
) -> Vec<NativeMatrixColumnNode> {
    let levels = &req.matrix_columns;
    let (tbl, col, groups) = collect_groups_with_blank(model, req, base_ctx, &levels[depth]);
    let mut out = Vec::with_capacity(groups.len());
    for g in groups {
        path.push(g.key.clone());
        steps.push((tbl.clone(), col.clone(), g.allowed.clone()));
        let mut vctx = base_ctx.clone();
        for (t, c, allowed) in steps.iter() {
            vctx.set_column_filter(t, c, allowed.clone());
        }
        let value = if primary_field.is_empty() {
            None
        } else {
            eval_field_opt(model, &vctx, &req.table_id, primary_field, agg)
        };
        let has_children = depth + 1 < levels.len();
        let expanded = has_children && is_column_expanded(req, path);
        let show_subtotal = expanded && column_subtotal_on(req, depth);
        let children = if expanded {
            let kids = build_tree(model, req, &vctx, agg, primary_field, depth + 1, path, steps, leaves_out);
            // v0.13 Rodada 2, Frente F: subtotal de coluna DEPOIS dos filhos
            // (como no Power BI Desktop) — reusa os mesmos `steps` (chave
            // deste grupo, sem o nível filho) já usados para `value` acima,
            // então a interseção linha×grupo sai do motor, nunca da soma dos
            // filhos no front-end (correto para DISTINCTCOUNT/AVERAGE).
            if show_subtotal {
                leaves_out.push(ColumnLeafPath { steps: steps.clone() });
            }
            kids
        } else {
            leaves_out.push(ColumnLeafPath { steps: steps.clone() });
            Vec::new()
        };
        steps.pop();
        path.pop();
        out.push(NativeMatrixColumnNode {
            key: g.key,
            label: g.label,
            has_children,
            expanded,
            value,
            show_subtotal,
            children,
        });
    }
    out
}

/// Reconstrói o contexto de filtro de um caminho de LINHA (chaves de cada nível
/// de `matrix_rows` até `path.len()`), andando pelos mesmos `collect_groups`
/// usados para construir a árvore de linhas — então reproduz exatamente os
/// mesmos conjuntos `allowed` por chave.
fn row_context_for_path(model: &DaxModel, req: &NativeVisualQueryRequest, base_ctx: &FilterContext, path: &[JsonValue]) -> FilterContext {
    let mut ctx = base_ctx.clone();
    for (depth, key) in path.iter().enumerate() {
        let Some(level) = req.matrix_rows.get(depth) else { break };
        let (tbl, col, groups) = collect_groups_with_blank(model, req, &ctx, level);
        if let Some(g) = groups.into_iter().find(|g| &g.key == key) {
            ctx.set_column_filter(&tbl, &col, g.allowed);
        }
    }
    ctx
}

fn row_values_for_leaves(
    model: &DaxModel,
    req: &NativeVisualQueryRequest,
    row_ctx: &FilterContext,
    leaves: &[ColumnLeafPath],
    agg: &str,
    primary_field: &str,
) -> Vec<Option<f64>> {
    leaves
        .iter()
        .map(|lp| {
            if primary_field.is_empty() {
                return None;
            }
            let mut c = row_ctx.clone();
            for (t, col, allowed) in &lp.steps {
                c.set_column_filter(t, col, allowed.clone());
            }
            eval_field_opt(model, &c, &req.table_id, primary_field, agg)
        })
        .collect()
}

// Recursive tree walk: the 8 arguments are the traversal state (model,
// request, context, path and output accumulators); bundling them in a struct
// would only move the same fields around.
#[allow(clippy::too_many_arguments)]
fn walk_rows(
    model: &DaxModel,
    req: &NativeVisualQueryRequest,
    base_ctx: &FilterContext,
    agg: &str,
    primary_field: &str,
    leaves: &[ColumnLeafPath],
    node: &mut NativeMatrixNode,
    path: &mut Vec<JsonValue>,
) {
    path.push(node.key.clone());
    let row_ctx = row_context_for_path(model, req, base_ctx, path);
    node.values = row_values_for_leaves(model, req, &row_ctx, leaves, agg, primary_field);
    for child in node.children.iter_mut() {
        walk_rows(model, req, base_ctx, agg, primary_field, leaves, child, path);
    }
    path.pop();
}

fn flatten_values(nodes: &[NativeMatrixColumnNode], out: &mut Vec<Option<f64>>) {
    for n in nodes {
        if n.expanded {
            flatten_values(&n.children, out);
            // v0.13 Rodada 2, Frente F: mesma ordem (filhos, depois o
            // subtotal do grupo) usada por `build_tree` para `leaves_out` —
            // `n.value` já é o subtotal do grupo (avaliado no motor).
            if n.show_subtotal {
                out.push(n.value);
            }
        } else {
            out.push(n.value);
        }
    }
}

/// v0.12 (membro em branco): sintetiza o nó de linha "Sem dados" quando
/// `matrix.rows` (construído por `query_planner::build_matrix_nodes`, que
/// usa `collect_groups` sem a sintetização de blank — mesmo problema das
/// colunas, mas fora do território desta frente) não tem nenhum nó cuja
/// chave seja `null`, MAS a dimensão de linhas tem órfãos visíveis. Sem
/// isso, a interseção linha×coluna da matriz pivotada nunca mostraria o
/// grupo em branco nas LINHAS (só nas colunas, via `build_tree` acima).
/// Só o primeiro nível é sintetizado (suficiente para o caso coberto pelo
/// corpus/teste); níveis mais profundos de uma hierarquia de linhas em
/// branco não são tentados aqui.
fn synthesize_blank_row_if_missing(
    model: &DaxModel,
    req: &NativeVisualQueryRequest,
    base_ctx: &FilterContext,
    existing_rows: &[NativeMatrixNode],
) -> Option<NativeMatrixNode> {
    if existing_rows.iter().any(|r| r.key.is_null()) {
        // Já existe (linha de dimensão literalmente em branco, que
        // `query_planner::build_matrix_nodes`/`collect_groups` já enumera
        // normalmente — sem precisar de órfão nenhum para aparecer).
        return None;
    }
    let level0 = req.matrix_rows.first()?;
    let (_tbl, _col, groups) = collect_groups_with_blank(model, req, base_ctx, level0);
    if !groups.iter().any(|g| g.key.is_null()) {
        return None;
    }
    Some(NativeMatrixNode {
        key: JsonValue::Null,
        label: BLANK_BUCKET_LABEL.to_string(),
        values: Vec::new(),
        row_total: None,
        has_children: false,
        expanded: false,
        children: Vec::new(),
    })
}

/// Gancho chamado por `query_planner::execute_visual_query_dax` quando
/// `req.matrix_columns` não é vazio. Troca `result.matrix.rows[*].values`
/// (que vinham por série/legenda, 1 nível) pelos valores por coluna VISÍVEL
/// da árvore de N níveis, e troca `column_totals` pelos subtotais de coluna
/// no contexto base (o "Total geral" de cada coluna/subtotal).
pub fn pivot_matrix_columns(model: &DaxModel, req: &NativeVisualQueryRequest, base_ctx: &FilterContext, agg: &str, result: &mut NativeVisualQueryResult) {
    let Some(matrix) = result.matrix.as_mut() else { return };
    let primary = req.y_axis_fields.first().cloned().unwrap_or_default();

    // v0.12 (membro em branco): injeta a linha "Sem dados" ANTES de montar
    // a árvore de colunas/percorrer as linhas, para que ela passe pelo
    // mesmo `walk_rows` (abaixo) que todo nó real — a interseção com cada
    // coluna/subtotal sai de brinde, igual às linhas reais.
    if let Some(blank_row) = synthesize_blank_row_if_missing(model, req, base_ctx, &matrix.rows) {
        matrix.rows.push(blank_row);
    }

    let mut leaves = Vec::new();
    let header = build_tree(model, req, base_ctx, agg, &primary, 0, &mut Vec::new(), &mut Vec::new(), &mut leaves);

    let mut column_totals = Vec::with_capacity(leaves.len());
    flatten_values(&header, &mut column_totals);
    matrix.column_totals = column_totals;

    for row in matrix.rows.iter_mut() {
        walk_rows(model, req, base_ctx, agg, &primary, &leaves, row, &mut Vec::new());
        // v0.12 (membro em branco): `row_total` ("a medida no contexto da
        // linha sem o filtro da coluna", ver docstring de `NativeMatrixNode`)
        // só é preenchido aqui para o nó sintético (os reais já vêm prontos
        // de `build_matrix_nodes`) — mesmo contexto que `walk_rows` monta
        // para a profundidade 0, sem interseção de coluna.
        if row.key.is_null() && row.label == BLANK_BUCKET_LABEL && row.row_total.is_none() {
            let row_ctx = row_context_for_path(model, req, base_ctx, std::slice::from_ref(&row.key));
            row.row_total = eval_field_opt(model, &row_ctx, &req.table_id, &primary, agg);
        }
    }
    matrix.column_header = Some(header);
    // v0.12 (membro em branco): com N níveis nas colunas, `execute_matrix_query`
    // nunca calculava `grand_total` (só quando `legendField` está em uso,
    // via `SeriesSpec::Legend` — `eval_row_total` retorna `None` para
    // `SeriesSpec::Fields`, o caso de todo matrix_columns pivotado). Sem
    // isso o "total geral bate com a medida sem filtro" (contrato do
    // membro em branco) fica impossível de verificar aqui — recalcula
    // direto, no mesmo contexto BASE (sem filtro nenhum) usado pela coluna
    // "Sem dados" sintetizada acima.
    if !primary.is_empty() {
        matrix.grand_total = eval_field_opt(model, base_ctx, &req.table_id, &primary, agg);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dax::query_planner::execute_visual_query;
    use crate::dax::{DaxModelSyncPayload, DaxRelationshipInput, DaxTableInput};

    /// Dados pensados para provar que o subtotal de coluna NUNCA é a soma dos
    /// filhos: `Cliente` C1 aparece em A×Norte E em B×Norte, então
    /// DISTINCTCOUNT(Cliente) na coluna Norte (3) é MENOR que a soma ingênua
    /// dos subtotais de linha (A×Norte=2 + B×Norte=2 = 4). O mesmo vale para
    /// AVERAGE(Valor) na coluna Sul: contagens desiguais por linha fazem a
    /// média ponderada (41,25) diferir da média simples dos subtotais
    /// ((5 + 53,3333…) / 2 = 29,1666…).
    fn sample_model() -> DaxModel {
        let row = |cat: &str, reg: &str, cli: &str, val: f64| {
            let mut m = serde_json::Map::new();
            m.insert("Categoria".into(), serde_json::json!(cat));
            m.insert("Regiao".into(), serde_json::json!(reg));
            m.insert("Cliente".into(), serde_json::json!(cli));
            m.insert("Valor".into(), serde_json::json!(val));
            m
        };
        let mut model = DaxModel::new();
        model.sync_from_payload(DaxModelSyncPayload { functions: vec![],
            tables: vec![DaxTableInput { calculation_group: None, 
                name: "fVendas".into(),
                columns: vec!["Categoria".into(), "Regiao".into(), "Cliente".into(), "Valor".into()],
                rows: vec![
                    row("A", "Norte", "C1", 10.0),
                    row("A", "Norte", "C2", 20.0),
                    row("A", "Sul", "C1", 5.0),
                    row("B", "Norte", "C3", 100.0),
                    row("B", "Norte", "C1", 15.0),
                    row("B", "Sul", "C3", 50.0),
                    row("B", "Sul", "C4", 70.0),
                    row("B", "Sul", "C2", 40.0),
                ],
                ..Default::default()
            }],
            relationships: Vec::<DaxRelationshipInput>::new(),
            measures: Vec::new(),
        });
        model
    }

    fn req(y_field: &str, agg: &str) -> NativeVisualQueryRequest {
        NativeVisualQueryRequest {
            visual_id: "mx1".into(),
            visual_type: "matrix".into(),
            table_id: "fVendas".into(),
            x_axis_field: Some("Categoria".into()),
            y_axis_fields: vec![y_field.into()],
            aggregation: Some(agg.into()),
            matrix_rows: vec![NativeGroupLevel { field: "Categoria".into(), date_part: None }],
            matrix_columns: vec![NativeGroupLevel { field: "Regiao".into(), date_part: None }],
            ..Default::default()
        }
    }

    #[test]
    fn distinctcount_column_subtotal_is_not_sum_of_children() {
        let model = sample_model();
        let res = execute_visual_query(&model, &req("Cliente", "DISTINCTCOUNT")).unwrap();
        let mx = res.matrix.unwrap();
        assert_eq!(mx.rows.iter().map(|r| r.label.as_str()).collect::<Vec<_>>(), vec!["A", "B"]);
        // A×Norte={C1,C2}=2, A×Sul={C1}=1, B×Norte={C3,C1}=2, B×Sul={C3,C4,C2}=3
        assert_eq!(mx.rows[0].values, vec![Some(2.0), Some(1.0)]); // A: Norte, Sul
        assert_eq!(mx.rows[1].values, vec![Some(2.0), Some(3.0)]); // B: Norte, Sul
        // Coluna Norte (subtotal, avaliado pelo motor): {C1,C2,C3} = 3, NÃO 2+2=4.
        // Coluna Sul: {C1,C3,C4,C2} = 4.
        assert_eq!(mx.column_totals, vec![Some(3.0), Some(4.0)]);
        let header = mx.column_header.unwrap();
        assert_eq!(header.iter().map(|c| c.label.as_str()).collect::<Vec<_>>(), vec!["Norte", "Sul"]);
        assert_eq!(header[0].value, Some(3.0));
        assert_eq!(header[1].value, Some(4.0));
        // Total geral (grand_total): DISTINCTCOUNT(Cliente) sem filtro
        // nenhum = {C1,C2,C3,C4}=4 — v0.12 (membro em branco): corrigido
        // nesta frente (`pivot_matrix_columns` recalcula `grand_total`
        // direto, já que `execute_matrix_query` só o calculava com legenda
        // — ver `SeriesSpec::eval_row_total`); o "total geral bate com a
        // medida sem filtro" (item B do contrato) agora vale também sem
        // legenda/com N níveis nas colunas, nunca 0 por omissão.
        assert_eq!(mx.grand_total, Some(4.0));
    }

    #[test]
    fn average_column_subtotal_is_weighted_not_mean_of_children() {
        let model = sample_model();
        let res = execute_visual_query(&model, &req("Valor", "AVERAGE")).unwrap();
        let mx = res.matrix.unwrap();
        // A×Norte=(10+20)/2=15, A×Sul=5, B×Norte=(100+15)/2=57.5, B×Sul=(50+70+40)/3=53.3333...
        assert_eq!(mx.rows[0].values, vec![Some(15.0), Some(5.0)]);
        assert_eq!(mx.rows[1].values[0], Some(57.5));
        assert!((mx.rows[1].values[1].unwrap() - 160.0 / 3.0).abs() < 1e-9);
        // Coluna Sul (subtotal ponderado pelo motor): valores {5,50,70,40} -> 165/4 = 41.25,
        // bem diferente da média simples dos subtotais de linha (5 + 53.3333)/2 = 29.1666...
        let sul = mx.column_totals[1].unwrap();
        assert!((sul - 41.25).abs() < 1e-9);
        assert!((sul - 29.1666).abs() > 1.0);
        // Coluna Norte: {10,20,100,15} -> 145/4 = 36.25
        assert!((mx.column_totals[0].unwrap() - 36.25).abs() < 1e-9);
    }

    #[test]
    fn collapsed_column_group_acts_as_a_single_leaf() {
        let model = sample_model();
        let mut r = req("Cliente", "DISTINCTCOUNT");
        // Com um único nível de coluna "Regiao", recolher não muda nada aqui
        // (não há sub-nível); o teste cobre o caminho de `is_column_expanded`
        // quando o próprio nível de topo está fora de `matrix_column_expanded`.
        r.matrix_column_expand_depth = 0;
        let res = execute_visual_query(&model, &r).unwrap();
        let mx = res.matrix.unwrap();
        assert_eq!(mx.column_header.unwrap().len(), 2);
        assert_eq!(mx.column_totals.len(), 2);
    }

    /// Regressão: ao expandir um nível de coluna, o nível FILHO deve enumerar
    /// só os valores que co-ocorrem com o pai (ex.: cidades de "Norte"), nunca
    /// todas as cidades da tabela inteira — senão colunas de outro grupo
    /// "vazam" para dentro do grupo expandido.
    #[test]
    fn expanding_a_column_group_only_enumerates_its_own_children() {
        let row = |cat: &str, reg: &str, cid: &str, cli: &str, val: f64| {
            let mut m = serde_json::Map::new();
            m.insert("Categoria".into(), serde_json::json!(cat));
            m.insert("Regiao".into(), serde_json::json!(reg));
            m.insert("Cidade".into(), serde_json::json!(cid));
            m.insert("Cliente".into(), serde_json::json!(cli));
            m.insert("Valor".into(), serde_json::json!(val));
            m
        };
        let mut model = DaxModel::new();
        model.sync_from_payload(DaxModelSyncPayload { functions: vec![],
            tables: vec![DaxTableInput { calculation_group: None, 
                name: "fVendas".into(),
                columns: vec!["Categoria".into(), "Regiao".into(), "Cidade".into(), "Cliente".into(), "Valor".into()],
                rows: vec![
                    row("A", "Norte", "Belem", "c1", 1.0),
                    row("A", "Norte", "Manaus", "c2", 2.0),
                    row("A", "Sul", "POA", "c3", 3.0),
                    row("A", "Sul", "Curitiba", "c4", 4.0),
                ],
                ..Default::default()
            }],
            relationships: Vec::new(),
            measures: Vec::new(),
        });
        let mut r = req("Cliente", "DISTINCTCOUNT");
        r.matrix_columns = vec![
            NativeGroupLevel { field: "Regiao".into(), date_part: None },
            NativeGroupLevel { field: "Cidade".into(), date_part: None },
        ];
        r.matrix_column_expanded = vec![vec![serde_json::json!("Norte")]];
        let res = execute_visual_query(&model, &r).unwrap();
        let header = res.matrix.unwrap().column_header.unwrap();
        let norte = header.iter().find(|n| n.label == "Norte").unwrap();
        assert!(norte.expanded);
        // Só Belem e Manaus (cidades de Norte) — nunca POA/Curitiba (de Sul).
        assert_eq!(norte.children.iter().map(|c| c.label.as_str()).collect::<Vec<_>>(), vec!["Belem", "Manaus"]);
        let sul = header.iter().find(|n| n.label == "Sul").unwrap();
        assert!(!sul.expanded);
        assert!(sul.children.is_empty());
    }

    /// v0.13 Rodada 2 (Frente F): modelo com overlap de clientes entre as
    /// DUAS cidades do grupo Norte (c1 está em Belem E em Manaus, para A) —
    /// prova que o subtotal de coluna "Total Norte" é DISTINCTCOUNT do
    /// motor (1), nunca a soma ingênua dos filhos (1+1=2).
    fn column_subtotal_model() -> DaxModel {
        let row = |cat: &str, reg: &str, cid: &str, cli: &str, val: f64| {
            let mut m = serde_json::Map::new();
            m.insert("Categoria".into(), serde_json::json!(cat));
            m.insert("Regiao".into(), serde_json::json!(reg));
            m.insert("Cidade".into(), serde_json::json!(cid));
            m.insert("Cliente".into(), serde_json::json!(cli));
            m.insert("Valor".into(), serde_json::json!(val));
            m
        };
        let mut model = DaxModel::new();
        model.sync_from_payload(DaxModelSyncPayload { functions: vec![],
            tables: vec![DaxTableInput { calculation_group: None,
                name: "fVendas".into(),
                columns: vec!["Categoria".into(), "Regiao".into(), "Cidade".into(), "Cliente".into(), "Valor".into()],
                rows: vec![
                    row("A", "Norte", "Belem", "c1", 1.0),
                    row("A", "Norte", "Manaus", "c1", 2.0),
                    row("A", "Sul", "POA", "c2", 3.0),
                    row("B", "Norte", "Belem", "c3", 4.0),
                ],
                ..Default::default()
            }],
            relationships: Vec::new(),
            measures: Vec::new(),
        });
        model
    }

    fn column_subtotal_req() -> NativeVisualQueryRequest {
        let mut r = req("Cliente", "DISTINCTCOUNT");
        r.matrix_columns = vec![
            NativeGroupLevel { field: "Regiao".into(), date_part: None },
            NativeGroupLevel { field: "Cidade".into(), date_part: None },
        ];
        r.matrix_column_expanded = vec![vec![serde_json::json!("Norte")]];
        // v0.13 Rodada 2 (Frente F): `..Default::default()` zera bool (false),
        // diferente do `#[serde(default = "default_true")]` que a requisição
        // real (JSON do front-end) usa — explicita aqui o padrão de produção.
        r.matrix_column_subtotals_enabled = true;
        r
    }

    /// Item 1 do contrato (Frente F): coluna de subtotal ao lado dos filhos
    /// expandidos, valor vindo do motor (interseção linha×grupo), nunca da
    /// soma dos filhos no front-end — crítico para DISTINCTCOUNT/AVERAGE.
    #[test]
    fn expanded_column_group_gets_a_subtotal_column_from_the_engine_not_summed() {
        let model = column_subtotal_model();
        let res = execute_visual_query(&model, &column_subtotal_req()).unwrap();
        let mx = res.matrix.unwrap();
        let header = mx.column_header.clone().unwrap();
        let norte = header.iter().find(|n| n.label == "Norte").unwrap();
        assert!(norte.expanded);
        // Subtotal ligado por padrão (sem `matrix_column_subtotals`/master desligados).
        assert!(norte.show_subtotal, "Norte expandido deveria mostrar subtotal por padrão");
        let sul = header.iter().find(|n| n.label == "Sul").unwrap();
        assert!(!sul.expanded && !sul.show_subtotal, "Sul não expandido não tem subtotal próprio");

        // Ordem das colunas visíveis: Belem, Manaus (filhos de Norte), subtotal de
        // Norte, Sul (folha, nível 0 recolhido) — 4 colunas, não 3.
        let row_a = mx.rows.iter().find(|r| r.label == "A").unwrap();
        assert_eq!(row_a.values.len(), 4);
        assert_eq!(row_a.values[0], Some(1.0)); // A×Belem: {c1}
        assert_eq!(row_a.values[1], Some(1.0)); // A×Manaus: {c1}
        // Subtotal "Total Norte" (A): DISTINCTCOUNT({c1}) = 1, NUNCA 1+1=2
        // (a soma ingênua dos filhos) — c1 está nas duas cidades.
        assert_eq!(row_a.values[2], Some(1.0));
        assert_eq!(row_a.values[3], Some(1.0)); // A×Sul (folha): {c2}
    }

    /// Item 1 do contrato: liga/desliga POR NÍVEL (`matrixFormat.columnSubtotals[depth]`).
    #[test]
    fn column_subtotal_disabled_for_level_removes_the_extra_column() {
        let model = column_subtotal_model();
        let mut r = column_subtotal_req();
        r.matrix_column_subtotals = vec![false]; // nível 0 (Regiao) desligado
        let res = execute_visual_query(&model, &r).unwrap();
        let mx = res.matrix.unwrap();
        let header = mx.column_header.clone().unwrap();
        let norte = header.iter().find(|n| n.label == "Norte").unwrap();
        assert!(norte.expanded && !norte.show_subtotal);
        // Só 3 colunas agora: Belem, Manaus, Sul — sem o subtotal "Total Norte".
        let row_a = mx.rows.iter().find(|r| r.label == "A").unwrap();
        assert_eq!(row_a.values.len(), 3);
        assert_eq!(row_a.values, vec![Some(1.0), Some(1.0), Some(1.0)]);
    }

    /// Item 1 do contrato: liga/desliga GERAL (`matrixFormat.columnSubtotalsEnabled`)
    /// vence mesmo sem nenhuma entrada por nível.
    #[test]
    fn column_subtotal_master_switch_off_removes_subtotal_regardless_of_level_array() {
        let model = column_subtotal_model();
        let mut r = column_subtotal_req();
        r.matrix_column_subtotals_enabled = false;
        let res = execute_visual_query(&model, &r).unwrap();
        let mx = res.matrix.unwrap();
        let header = mx.column_header.unwrap();
        assert!(header.iter().all(|n| !n.show_subtotal));
        let row_a = mx.rows.iter().find(|r| r.label == "A").unwrap();
        assert_eq!(row_a.values.len(), 3);
    }

    /// v0.12 (membro em branco): DUAS dimensões (`dCategoria` nas linhas,
    /// `dRegiao` nas colunas), NENHUMA com linha literalmente em branco —
    /// só órfãos do fato de cada lado (e um órfão dos dois lados ao mesmo
    /// tempo, para testar a interseção branco×branco). A matriz tem que
    /// mostrar "Sem dados" nas linhas E nas colunas (o bug relatado: esta
    /// frente herdou `matrix_columns.rs` sem auditoria — `build_tree`,
    /// usado só pelas COLUNAS, nunca sintetizava o bucket), e o total geral
    /// (`grand_total`, calculado pelo motor sem filtro nenhum) tem que
    /// bater com SUM(Valor) de todo o fato.
    #[test]
    fn matrix_with_orphan_fk_shows_blank_member_in_rows_and_columns() {
        let fact_row = |cat_id: i64, regiao_id: i64, val: f64| {
            let mut m = serde_json::Map::new();
            m.insert("CategoriaId".into(), serde_json::json!(cat_id));
            m.insert("RegiaoId".into(), serde_json::json!(regiao_id));
            m.insert("Valor".into(), serde_json::json!(val));
            m
        };
        let dim_row = |id: i64, nome: &str| {
            let mut m = serde_json::Map::new();
            m.insert("Id".into(), serde_json::json!(id));
            m.insert("Nome".into(), serde_json::json!(nome));
            m
        };
        let mut model = DaxModel::new();
        model.sync_from_payload(DaxModelSyncPayload { functions: vec![],
            tables: vec![
                DaxTableInput {
                    name: "dCategoria".into(),
                    columns: vec!["Id".into(), "Nome".into()],
                    rows: vec![dim_row(1, "A"), dim_row(2, "B")],
                    ..Default::default()
                },
                DaxTableInput {
                    name: "dRegiao".into(),
                    columns: vec!["Id".into(), "Nome".into()],
                    rows: vec![dim_row(10, "Norte"), dim_row(20, "Sul")],
                    ..Default::default()
                },
                DaxTableInput {
                    name: "fVendas".into(),
                    columns: vec!["CategoriaId".into(), "RegiaoId".into(), "Valor".into()],
                    rows: vec![
                        fact_row(1, 10, 100.0),  // A x Norte
                        fact_row(1, 20, 50.0),   // A x Sul
                        fact_row(2, 10, 200.0),  // B x Norte
                        fact_row(99, 10, 500.0), // Sem dados (linha) x Norte — órfão de CategoriaId
                        fact_row(1, 99, 30.0),   // A x Sem dados (coluna) — órfão de RegiaoId
                        fact_row(99, 99, 7.0),   // Sem dados x Sem dados — órfão dos dois lados
                    ],
                    ..Default::default()
                },
            ],
            relationships: vec![
                DaxRelationshipInput {
                    from_table: "fVendas".into(),
                    from_column: "CategoriaId".into(),
                    to_table: "dCategoria".into(),
                    to_column: "Id".into(),
                    cross_filter_direction: "single".into(),
                    is_active: true, cardinality: "N:1".into(), },
                DaxRelationshipInput {
                    from_table: "fVendas".into(),
                    from_column: "RegiaoId".into(),
                    to_table: "dRegiao".into(),
                    to_column: "Id".into(),
                    cross_filter_direction: "single".into(),
                    is_active: true, cardinality: "N:1".into(), },
            ],
            measures: Vec::new(),
        });

        let r = NativeVisualQueryRequest {
            visual_id: "mx-orphan".into(),
            visual_type: "matrix".into(),
            table_id: "fVendas".into(),
            x_axis_field: Some("dCategoria.Nome".into()),
            y_axis_fields: vec!["Valor".into()],
            aggregation: Some("SUM".into()),
            matrix_rows: vec![NativeGroupLevel { field: "dCategoria.Nome".into(), date_part: None }],
            matrix_columns: vec![NativeGroupLevel { field: "dRegiao.Nome".into(), date_part: None }],
            ..Default::default()
        };
        let res = execute_visual_query(&model, &r).unwrap();
        let mx = res.matrix.unwrap();

        // Linhas: A, B, e o grupo em branco (órfãos de CategoriaId) — nunca descartado.
        let row_labels: Vec<&str> = mx.rows.iter().map(|row| row.label.as_str()).collect();
        assert!(row_labels.contains(&"Sem dados"), "linhas da matriz: {:?}", row_labels);
        let blank_row = mx.rows.iter().find(|row| row.label == "Sem dados").expect("linha em branco");
        assert!(blank_row.key.is_null(), "chave da linha em branco deve ser null, não a string");

        // Colunas: Norte, Sul, e TAMBÉM "Sem dados" (órfãos de RegiaoId) —
        // o bug relatado: `build_tree`/`collect_groups` nunca sintetizava
        // esse bucket, só visível aqui porque a dimensão de colunas (dRegiao)
        // não tem NENHUMA linha literal em branco.
        let header = mx.column_header.clone().expect("cabeçalho de colunas N níveis");
        let col_labels: Vec<&str> = header.iter().map(|n| n.label.as_str()).collect();
        assert!(col_labels.contains(&"Sem dados"), "colunas da matriz: {:?}", col_labels);
        let blank_col = header.iter().find(|n| n.label == "Sem dados").expect("coluna em branco");
        assert!(blank_col.key.is_null(), "chave da coluna em branco deve ser null, não a string");

        let norte_idx = header.iter().position(|n| n.label == "Norte").unwrap();
        let sul_idx = header.iter().position(|n| n.label == "Sul").unwrap();
        let blank_col_idx = header.iter().position(|n| n.label == "Sem dados").unwrap();

        // Linha A: Norte=100, Sul=50, Sem dados(coluna)=30.
        let row_a = mx.rows.iter().find(|row| row.label == "A").unwrap();
        assert_eq!(row_a.values[norte_idx], Some(100.0));
        assert_eq!(row_a.values[sul_idx], Some(50.0));
        assert_eq!(row_a.values[blank_col_idx], Some(30.0));

        // Linha B: Norte=200, Sul/Sem dados sem valor.
        let row_b = mx.rows.iter().find(|row| row.label == "B").unwrap();
        assert_eq!(row_b.values[norte_idx], Some(200.0));

        // Linha Sem dados: Norte=500 (CategoriaId=99/RegiaoId=10), Sem
        // dados(coluna)=7 (órfão dos dois lados) — a interseção branco×branco
        // sai de brinde, sem código extra.
        assert_eq!(blank_row.values[norte_idx], Some(500.0));
        assert_eq!(blank_row.values[blank_col_idx], Some(7.0));

        // Total geral da matriz = SUM(Valor) sem filtro nenhum =
        // 100+50+200+500+30+7=887, batendo com a medida calculada direto
        // (sem passar pela matriz) — "o total do visual tem que bater com
        // o total da medida sem filtro".
        let unfiltered = eval_field_opt(&model, &FilterContext::default(), "fVendas", "Valor", "SUM");
        assert_eq!(unfiltered, Some(887.0));
        assert_eq!(mx.grand_total, unfiltered, "total geral da matriz tem que bater com a medida sem filtro");
    }

    /// v0.12 (membro em branco): o `FilterContext` ("in [BLANK]") numa
    /// coluna de dimensão já inclui os órfãos do fato — confirma o
    /// comportamento de `DaxModel::get_visible_row_indices`/
    /// `blank_member_visible` (`dax/mod.rs`, Frente B) que a UI (segmentador
    /// e filtro cruzado — `blankMember.ts`) agora depende: um filtro
    /// `{tbl: {col: {Blank}}}` tem que trazer SÓ os órfãos (sem nenhuma
    /// linha de dimensão literal em branco neste modelo).
    #[test]
    fn filter_context_in_blank_includes_orphan_fact_rows() {
        let fact_row = |cat_id: i64, val: f64| {
            let mut m = serde_json::Map::new();
            m.insert("CategoriaId".into(), serde_json::json!(cat_id));
            m.insert("Valor".into(), serde_json::json!(val));
            m
        };
        let dim_row = |id: i64, nome: &str| {
            let mut m = serde_json::Map::new();
            m.insert("Id".into(), serde_json::json!(id));
            m.insert("Nome".into(), serde_json::json!(nome));
            m
        };
        let mut model = DaxModel::new();
        model.sync_from_payload(DaxModelSyncPayload { functions: vec![],
            tables: vec![
                DaxTableInput {
                    name: "dCategoria".into(),
                    columns: vec!["Id".into(), "Nome".into()],
                    rows: vec![dim_row(1, "A"), dim_row(2, "B")],
                    ..Default::default()
                },
                DaxTableInput {
                    name: "fVendas".into(),
                    columns: vec!["CategoriaId".into(), "Valor".into()],
                    rows: vec![fact_row(1, 100.0), fact_row(2, 200.0), fact_row(99, 500.0)],
                    ..Default::default()
                },
            ],
            relationships: vec![DaxRelationshipInput {
                from_table: "fVendas".into(),
                from_column: "CategoriaId".into(),
                to_table: "dCategoria".into(),
                to_column: "Id".into(),
                cross_filter_direction: "single".into(),
                is_active: true, cardinality: "N:1".into(), }],
            measures: Vec::new(),
        });

        let mut blank_ctx = FilterContext::default();
        let mut allowed = HashSet::new();
        allowed.insert(ValueKey::Blank);
        blank_ctx.set_column_filter("dCategoria", "Nome", allowed);
        let blank_sum = eval_field_opt(&model, &blank_ctx, "fVendas", "Valor", "SUM");
        assert_eq!(blank_sum, Some(500.0), "filtro BLANK na dimensão tem que incluir o órfão (500), não dar 0/None");

        // Controle: um filtro por valor nomeado continua excluindo o órfão.
        let mut named_ctx = FilterContext::default();
        let mut named = HashSet::new();
        named.insert(ValueKey::Text("a".into()));
        named_ctx.set_column_filter("dCategoria", "Nome", named);
        assert_eq!(eval_field_opt(&model, &named_ctx, "fVendas", "Valor", "SUM"), Some(100.0));
    }
}
