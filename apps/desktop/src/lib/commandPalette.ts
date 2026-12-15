/**
 * @license
 * SPDX-License-Identifier: 0BSD
 */

import { BiState } from '../store/types';
import { hasEtlQuery } from '../store/useBiStore';
import { SHORTCUTS, formatCombos, isMacPlatform } from '../services/shortcuts/registry';
import { getTranslation, SupportedLanguage } from '../i18n';
import { fuzzyScore, normalizeSearch } from './search';

export type CommandItemType = 'page' | 'visual' | 'measure' | 'table' | 'column' | 'query' | 'action';

export interface CommandItem {
  id: string;
  type: CommandItemType;
  /** Texto exibido (nome do item). */
  label: string;
  /** Linha secundária, ex.: nome da tabela de uma medida, ou "Página 2". */
  sublabel?: string;
  /** Atalho formatado (ex.: "Ctrl+S"), só para `type === 'action'`. */
  shortcutHint?: string;
  /** Texto usado na busca fuzzy, além de `label`/`sublabel` (ex.: displayFolder). */
  keywords?: string;
  run: () => void;
}

/** Rótulo de grupo (por tipo), por idioma — usado para agrupar os resultados na UI. */
export const COMMAND_GROUP_LABEL: Record<CommandItemType, Record<SupportedLanguage, string>> = {
  page: { 'pt-BR': 'Páginas', 'en-US': 'Pages', 'es-ES': 'Páginas', 'fr-FR': "Pages" },
  visual: { 'pt-BR': 'Visuais', 'en-US': 'Visuals', 'es-ES': 'Visuales', 'fr-FR': "Visuels" },
  measure: { 'pt-BR': 'Medidas', 'en-US': 'Measures', 'es-ES': 'Medidas', 'fr-FR': "Mesures" },
  table: { 'pt-BR': 'Tabelas e colunas', 'en-US': 'Tables and columns', 'es-ES': 'Tablas y columnas', 'fr-FR': "Tables et colonnes" },
  column: { 'pt-BR': 'Tabelas e colunas', 'en-US': 'Tables and columns', 'es-ES': 'Tablas y columnas', 'fr-FR': "Tables et colonnes" },
  query: { 'pt-BR': 'Consultas (Power Query)', 'en-US': 'Queries (Power Query)', 'es-ES': 'Consultas (Power Query)', 'fr-FR': "Requêtes (Power Query)" },
  action: { 'pt-BR': 'Ações', 'en-US': 'Actions', 'es-ES': 'Acciones', 'fr-FR': "Actions" },
};

/**
 * Prefixos (ao estilo VS Code): '>' só ações, '#' só medidas, '@' só
 * páginas. Sem prefixo, busca em tudo. Devolve o tipo restrito (ou
 * `null` para "tudo") e o resto da query sem o prefixo.
 */
export function parsePrefix(raw: string): { restrictTo: CommandItemType[] | null; query: string } {
  const text = raw.trimStart();
  if (text.startsWith('>')) return { restrictTo: ['action'], query: text.slice(1) };
  if (text.startsWith('#')) return { restrictTo: ['measure'], query: text.slice(1) };
  if (text.startsWith('@')) return { restrictTo: ['page'], query: text.slice(1) };
  return { restrictTo: null, query: text };
}

/**
 * v0.13 Rodada 2 (Frente E): monta a lista completa de itens indexáveis
 * pela Paleta de Comandos (Ctrl+K / Ctrl+Shift+P) a partir do estado atual
 * da store — páginas, visuais, medidas, tabelas/colunas, consultas do
 * Power Query e TODAS as ações do registro central de atalhos
 * (`src/services/shortcuts/registry.ts`), além dos comandos fixos (ver
 * `registry.ts`: `model.newMeasure`, `view.toggleTheme`, `daxquery.open`,
 * `file.exportPbip`, `window.new`, que também aparecem no diálogo Ctrl+/).
 */
export function buildCommandItems(state: BiState): CommandItem[] {
  const items: CommandItem[] = [];
  const isMac = isMacPlatform();

  // --- Páginas ---
  for (const page of state.pages) {
    items.push({
      id: `page:${page.id}`,
      type: 'page',
      label: page.name,
      sublabel: `${page.visuals.length} visual(is)`,
      run: () => state.setActivePageId(page.id),
    });
  }

  // --- Visuais (todas as páginas) ---
  for (const page of state.pages) {
    for (const visual of page.visuals) {
      items.push({
        id: `visual:${visual.id}`,
        type: 'visual',
        label: visual.title || visual.type,
        sublabel: page.name,
        keywords: visual.type,
        run: () => {
          state.setActivePageId(page.id);
          state.setSelectedVisualIds([visual.id]);
          state.setPendingScrollToVisualId(visual.id);
        },
      });
    }
  }

  // --- Medidas ---
  for (const measure of state.measures) {
    items.push({
      id: `measure:${measure.id}`,
      type: 'measure',
      label: measure.name,
      sublabel: measure.tableName,
      keywords: measure.displayFolder || '',
      run: () => state.openCustomMeasureModal(measure.id),
    });
  }

  // --- Tabelas, colunas e consultas do Power Query ---
  for (const table of state.tables) {
    items.push({
      id: `table:${table.id}`,
      type: 'table',
      label: table.name,
      sublabel: `${table.columns.length} coluna(s)`,
      run: () => {
        state.setActiveView('data');
        state.setPendingDataViewTableId(table.id);
      },
    });
    for (const column of table.columns) {
      items.push({
        id: `column:${table.id}:${column.id}`,
        type: 'column',
        label: column.name,
        sublabel: table.name,
        run: () => {
          state.setActiveView('data');
          state.setPendingDataViewTableId(table.id);
        },
      });
    }
    if (hasEtlQuery(state.appliedSteps[table.id])) {
      items.push({
        id: `query:${table.id}`,
        type: 'query',
        label: table.name,
        sublabel: 'Power Query',
        run: () => {
          state.setActiveView('query');
          state.setPendingQueryEditorTableId(table.id);
        },
      });
    }
  }

  // --- Ações do registro central de atalhos (src/services/shortcuts/registry.ts) ---
  for (const def of SHORTCUTS) {
    const label = def.label['pt-BR'];
    const hint = def.combos.length ? formatCombos(def.combos, isMac) : undefined;
    items.push({
      id: `action:${def.id}`,
      type: 'action',
      label,
      shortcutHint: hint,
      run: () => {
        if (def.action) {
          def.action(new KeyboardEvent('keydown'));
        }
        // `handledElsewhere` sem `action` (ex.: Ctrl+Z no canvas): a
        // paleta não tem como redisparar um listener local existente —
        // o item fica visível/buscável (paridade com o diálogo Ctrl+/)
        // mas só dispara de fato quando tiver `action` própria.
      },
    });
  }

  return items;
}

/**
 * Filtra e ordena `items` pela busca (com suporte a prefixos '>' / '#' /
 * '@') e por recência (`recentIds`, mais recente primeiro, só quando a
 * busca está vazia).
 */
export function filterCommandItems(
  items: CommandItem[],
  rawQuery: string,
  recentIds: string[] = []
): CommandItem[] {
  const { restrictTo, query } = parsePrefix(rawQuery);
  const pool = restrictTo ? items.filter(i => restrictTo.includes(i.type)) : items;

  if (!normalizeSearch(query)) {
    if (!recentIds.length) return pool;
    const byId = new Map(pool.map(i => [i.id, i]));
    const recent = recentIds.map(id => byId.get(id)).filter((i): i is CommandItem => !!i);
    const recentIdSet = new Set(recent.map(i => i.id));
    return [...recent, ...pool.filter(i => !recentIdSet.has(i.id))];
  }

  const scored: { item: CommandItem; score: number }[] = [];
  for (const item of pool) {
    const haystack = `${item.label} ${item.sublabel || ''} ${item.keywords || ''}`;
    const score = fuzzyScore(haystack, query);
    if (score !== null) scored.push({ item, score });
  }
  scored.sort((a, b) => b.score - a.score);
  return scored.map(s => s.item);
}

export { getTranslation };
