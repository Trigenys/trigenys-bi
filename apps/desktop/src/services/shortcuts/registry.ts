/**
 * @license
 * SPDX-License-Identifier: 0BSD
 */

import { useBiStore } from '../../store/useBiStore';
import { exportProjectToFile } from '../../lib/storage';
import { getTranslation } from '../../i18n';
import { showShortcutToast } from './toastBus';
import { emitShortcutAction } from './actionBus';
import { ShortcutCombo, ShortcutDef } from './types';

export * from './types';
export { showShortcutToast, subscribeShortcutToast } from './toastBus';
export { emitShortcutAction, subscribeShortcutAction } from './actionBus';

/** true em macOS (Cmd no lugar de Ctrl) — paridade com apps de escritório nativos. */
export function isMacPlatform(): boolean {
  if (typeof navigator === 'undefined') return false;
  const platform = (navigator as any).userAgentData?.platform || navigator.platform || navigator.userAgent || '';
  return /Mac|iPhone|iPad|iPod/i.test(platform);
}

/** Normaliza uma combinação + plataforma numa chave estável p/ comparação e exibição. */
export function comboKey(combo: ShortcutCombo): string {
  const parts: string[] = [];
  if (combo.mod) parts.push('mod');
  if (combo.shift) parts.push('shift');
  if (combo.alt) parts.push('alt');
  parts.push(combo.key.toLowerCase());
  return parts.join('+');
}

/** Rótulo visível da combinação (ex.: "Ctrl+S" ou "Cmd+S" no Mac). */
export function formatCombo(combo: ShortcutCombo, isMac = isMacPlatform()): string {
  const parts: string[] = [];
  if (combo.mod) parts.push(isMac ? 'Cmd' : 'Ctrl');
  if (combo.shift) parts.push('Shift');
  if (combo.alt) parts.push(isMac ? 'Option' : 'Alt');
  const keyLabels: Record<string, string> = {
    arrowleft: '←',
    arrowright: '→',
    arrowup: '↑',
    arrowdown: '↓',
    pageup: 'PageUp',
    pagedown: 'PageDown',
    delete: 'Delete',
    enter: 'Enter',
    escape: 'Esc',
    '/': '/',
    '?': '?',
  };
  const lowerKey = combo.key.toLowerCase();
  const label = keyLabels[lowerKey] || (combo.key.length === 1 ? combo.key.toUpperCase() : combo.key);
  parts.push(label);
  return parts.join('+');
}

/** Rótulo de uma lista de combos equivalentes, ex.: "Ctrl+P ou Ctrl+E". */
export function formatCombos(combos: ShortcutCombo[], isMac = isMacPlatform()): string {
  return combos.map(c => formatCombo(c, isMac)).join(' ou ');
}

export function matchesCombo(e: KeyboardEvent, combo: ShortcutCombo, isMac = isMacPlatform()): boolean {
  const modPressed = isMac ? e.metaKey : e.ctrlKey;
  const otherModPressed = isMac ? e.ctrlKey : e.metaKey;
  if (otherModPressed) return false; // nunca interpreta Ctrl+Cmd misturado
  if (!!combo.mod !== modPressed) return false;
  if (!!combo.shift !== e.shiftKey) return false;
  if (!!combo.alt !== e.altKey) return false;

  const key = e.key;
  if (combo.key.length === 1) {
    return key.toLowerCase() === combo.key.toLowerCase();
  }
  return key.toLowerCase() === combo.key.toLowerCase() || key === combo.key;
}

function isEditableTarget(el: EventTarget | null): boolean {
  const htmlEl = el as HTMLElement | null;
  if (!htmlEl || typeof htmlEl.tagName !== 'string') return false;
  const tag = htmlEl.tagName;
  if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return true;
  if (htmlEl.isContentEditable) return true;
  // Editor de fórmulas DAX (FormulaEditor) e outros campos marcados explicitamente.
  if (htmlEl.closest?.('[data-formula-editor], [contenteditable="true"]')) return true;
  return false;
}

export function isFocusInEditable(): boolean {
  if (typeof document === 'undefined') return false;
  return isEditableTarget(document.activeElement);
}

async function doSaveProject(): Promise<void> {
  const { t, lang } = currentTranslation();
  await useBiStore.getState().saveProject();
  const failedMarker = 'Falha ao salvar';
  const lastSavedAt = useBiStore.getState().lastSavedAt;
  if (lastSavedAt === failedMarker || lastSavedAt === t.common.saveFailed) {
    showShortcutToast(t.shortcuts.toastSaveFailed, 'error');
  } else {
    showShortcutToast(t.shortcuts.toastSaved, 'success');
  }
}

async function doSaveAs(): Promise<void> {
  const state = useBiStore.getState();
  const projectState = state.getProjectState();
  const { t } = currentTranslation();
  try {
    const result = await exportProjectToFile(projectState, `${state.projectName.replace(/\s+/g, '_')}.insight`);
    if (result.saved) {
      showShortcutToast(t.shortcuts.toastExported, 'success');
    }
  } catch (err: any) {
    console.error('Erro ao exportar .insight:', err);
    showShortcutToast(`${t.shortcuts.toastSaveFailed}: ${err?.message || err}`, 'error');
  }
}

function currentTranslation() {
  const lang = useBiStore.getState().language;
  return { t: getTranslation(lang), lang };
}

function goToPage(delta: 1 | -1): void {
  const state = useBiStore.getState();
  const pages = state.pages;
  if (!pages.length) return;
  const idx = pages.findIndex(p => p.id === state.activePageId);
  if (idx === -1) return;
  const nextIdx = idx + delta;
  if (nextIdx < 0 || nextIdx >= pages.length) return;
  state.setActivePageId(pages[nextIdx].id);
}

/**
 * Registro central de atalhos (v0.11). Fonte única de verdade para:
 * - o hook global (useGlobalShortcuts) que realmente despacha as ações;
 * - os tooltips da faixa (Ribbon);
 * - o diálogo "Atalhos de teclado" (Ctrl+/ ou ?).
 *
 * Itens com `handledElsewhere: true` já têm um listener próprio existente
 * no código (ver referências nos comentários) — ficam aqui só para
 * aparecer no diálogo/tooltip e participar da checagem de conflitos,
 * nunca para serem redisparados pelo hook global.
 */
export const SHORTCUTS: ShortcutDef[] = [
  // --- Arquivo (global) ---
  {
    id: 'file.save',
    category: 'file',
    combos: [{ key: 's', mod: true }],
    label: { 'pt-BR': 'Salvar', 'en-US': 'Save', 'es-ES': 'Guardar', 'fr-FR': "Enregistrer" },
    allowInEditable: true,
    action: () => {
      void doSaveProject();
    },
  },
  {
    id: 'file.saveAs',
    category: 'file',
    combos: [{ key: 's', mod: true, shift: true }],
    label: { 'pt-BR': 'Salvar como', 'en-US': 'Save As', 'es-ES': 'Guardar como', 'fr-FR': "Enregistrer sous" },
    allowInEditable: true,
    action: () => doSaveAs(),
  },
  {
    id: 'file.open',
    category: 'file',
    combos: [{ key: 'o', mod: true }],
    label: { 'pt-BR': 'Abrir projeto', 'en-US': 'Open project', 'es-ES': 'Abrir proyecto', 'fr-FR': "Ouvrir un projet" },
    allowInEditable: true,
    action: () => emitShortcutAction('open-project-file'),
  },
  {
    id: 'file.new',
    category: 'file',
    combos: [{ key: 'n', mod: true }],
    label: { 'pt-BR': 'Novo projeto', 'en-US': 'New project', 'es-ES': 'Nuevo proyecto', 'fr-FR': "Nouveau projet" },
    allowInEditable: true,
    action: () => emitShortcutAction('new-project-modal'),
  },
  {
    id: 'file.exportPdf',
    category: 'file',
    combos: [{ key: 'p', mod: true }, { key: 'e', mod: true }],
    label: { 'pt-BR': 'Exportar PDF', 'en-US': 'Export to PDF', 'es-ES': 'Exportar a PDF', 'fr-FR': "Exporter en PDF" },
    allowInEditable: true,
    // Abre o modal de PDF (multipágina, diálogo nativo); window.print() não
    // faz nada útil no webview do Tauri.
    action: () => emitShortcutAction('export-pdf'),
  },
  {
    id: 'data.refresh',
    category: 'file',
    combos: [{ key: 'F5' }],
    label: { 'pt-BR': 'Atualizar dados', 'en-US': 'Refresh data', 'es-ES': 'Actualizar datos', 'fr-FR': "Actualiser les données" },
    allowInEditable: true,
    action: () => {
      void useBiStore.getState().refreshAllData();
    },
  },

  // --- Canvas do Relatório ---
  {
    id: 'canvas.copy',
    category: 'canvas',
    combos: [{ key: 'c', mod: true }],
    label: { 'pt-BR': 'Copiar visual', 'en-US': 'Copy visual', 'es-ES': 'Copiar visual', 'fr-FR': "Copier le visuel" },
    scope: ['report'],
    action: () => useBiStore.getState().copySelectedVisuals(),
  },
  {
    id: 'canvas.paste',
    category: 'canvas',
    combos: [{ key: 'v', mod: true }],
    label: { 'pt-BR': 'Colar visual', 'en-US': 'Paste visual', 'es-ES': 'Pegar visual', 'fr-FR': "Coller le visuel" },
    scope: ['report'],
    action: () => useBiStore.getState().pasteVisuals(),
  },
  {
    id: 'canvas.duplicate',
    category: 'canvas',
    combos: [{ key: 'd', mod: true }],
    label: { 'pt-BR': 'Duplicar visual', 'en-US': 'Duplicate visual', 'es-ES': 'Duplicar visual', 'fr-FR': "Dupliquer le visuel" },
    scope: ['report'],
    action: () => useBiStore.getState().duplicateSelectedVisuals(),
  },
  {
    id: 'canvas.delete',
    category: 'canvas',
    combos: [{ key: 'Delete' }],
    label: { 'pt-BR': 'Excluir visual', 'en-US': 'Delete visual', 'es-ES': 'Eliminar visual', 'fr-FR': "Supprimer le visuel" },
    scope: ['report'],
    // v0.6.0: já tratado em ReportView.tsx (Delete/Backspace) — mantém aqui
    // só para aparecer no diálogo/tooltip sem duplicar o listener.
    handledElsewhere: true,
  },
  {
    id: 'canvas.selectAll',
    category: 'canvas',
    combos: [{ key: 'a', mod: true }],
    label: { 'pt-BR': 'Selecionar todos os visuais', 'en-US': 'Select all visuals', 'es-ES': 'Seleccionar todos los visuales', 'fr-FR': "Sélectionner tous les visuels" },
    scope: ['report'],
    action: () => useBiStore.getState().selectAllVisualsOnPage(),
  },

  // --- Navegação de páginas (Relatório) ---
  {
    id: 'navigation.prevPage',
    category: 'navigation',
    combos: [{ key: 'PageUp', mod: true }],
    label: { 'pt-BR': 'Página anterior', 'en-US': 'Previous page', 'es-ES': 'Página anterior', 'fr-FR': "Page précédente" },
    scope: ['report'],
    allowInEditable: true,
    action: () => goToPage(-1),
  },
  {
    id: 'navigation.nextPage',
    category: 'navigation',
    combos: [{ key: 'PageDown', mod: true }],
    label: { 'pt-BR': 'Próxima página', 'en-US': 'Next page', 'es-ES': 'Página siguiente', 'fr-FR': "Page suivante" },
    scope: ['report'],
    allowInEditable: true,
    action: () => goToPage(1),
  },

  // --- Visualização ---
  {
    id: 'view.presentationMode',
    category: 'view',
    combos: [{ key: 'F11' }, { key: 'f', mod: true, shift: true }],
    label: { 'pt-BR': 'Modo Apresentação', 'en-US': 'Presentation mode', 'es-ES': 'Modo presentación', 'fr-FR': "Mode présentation" },
    scope: ['report'],
    allowInEditable: true,
    action: () => useBiStore.getState().setIsPresentationMode(true),
  },
  {
    id: 'view.exitPresentation',
    category: 'view',
    combos: [{ key: 'Escape' }],
    label: { 'pt-BR': 'Sair do Modo Apresentação', 'en-US': 'Exit presentation mode', 'es-ES': 'Salir del modo presentación', 'fr-FR': "Quitter le mode présentation" },
    // App.tsx: já trata Escape para sair do Modo Apresentação, globalmente.
    handledElsewhere: true,
  },
  {
    id: 'canvas.undo',
    category: 'edit',
    combos: [{ key: 'z', mod: true }],
    label: { 'pt-BR': 'Desfazer', 'en-US': 'Undo', 'es-ES': 'Deshacer', 'fr-FR': "Annuler" },
    scope: ['report'],
    // ReportView.tsx: já trata Ctrl+Z no canvas.
    handledElsewhere: true,
  },
  {
    id: 'canvas.redo',
    category: 'edit',
    combos: [{ key: 'y', mod: true }, { key: 'z', mod: true, shift: true }],
    label: { 'pt-BR': 'Refazer', 'en-US': 'Redo', 'es-ES': 'Rehacer', 'fr-FR': "Rétablir" },
    scope: ['report'],
    // ReportView.tsx: já trata Ctrl+Y / Ctrl+Shift+Z no canvas.
    handledElsewhere: true,
  },
  {
    id: 'view.collapsePanes',
    category: 'view',
    combos: [{ key: 'F1', mod: true }],
    label: { 'pt-BR': 'Recolher/expandir painéis', 'en-US': 'Collapse/expand panes', 'es-ES': 'Contraer/expandir paneles', 'fr-FR': "Réduire/développer les volets" },
    // App.tsx: já trata Ctrl+F1 globalmente (v0.10.0).
    handledElsewhere: true,
  },
  {
    id: 'daxquery.run',
    category: 'daxquery',
    combos: [{ key: 'Enter', mod: true }],
    label: { 'pt-BR': 'Executar consulta', 'en-US': 'Run query', 'es-ES': 'Ejecutar consulta', 'fr-FR': "Exécuter la requête" },
    scope: ['daxquery'],
    allowInEditable: true,
    // DaxQueryView.tsx: já trata Ctrl+Enter para executar a consulta.
    handledElsewhere: true,
  },

  // --- Ajuda ---
  {
    id: 'help.shortcuts',
    category: 'help',
    combos: [{ key: '/', mod: true }, { key: '?' }],
    label: { 'pt-BR': 'Atalhos de teclado', 'en-US': 'Keyboard shortcuts', 'es-ES': 'Atajos de teclado', 'fr-FR': "Raccourcis clavier" },
    action: () => useBiStore.getState().setShortcutsModalOpen(true),
  },

  // --- Paleta de comandos (v0.13 Rodada 2, Frente E) ---
  {
    id: 'palette.open',
    category: 'palette',
    combos: [{ key: 'k', mod: true }, { key: 'p', mod: true, shift: true }],
    label: { 'pt-BR': 'Paleta de comandos', 'en-US': 'Command palette', 'es-ES': 'Paleta de comandos', 'fr-FR': "Palette de commandes" },
    allowInEditable: true,
    action: () => useBiStore.getState().setCommandPaletteOpen(true),
  },
  {
    id: 'model.newMeasure',
    category: 'palette',
    combos: [],
    label: { 'pt-BR': 'Nova medida', 'en-US': 'New measure', 'es-ES': 'Nueva medida', 'fr-FR': "Nouvelle mesure" },
    action: () => useBiStore.getState().openCustomMeasureModal(),
  },
  {
    id: 'view.toggleTheme',
    category: 'palette',
    combos: [],
    label: { 'pt-BR': 'Alternar tema', 'en-US': 'Toggle theme', 'es-ES': 'Alternar tema', 'fr-FR': "Changer de thème" },
    action: () => useBiStore.getState().toggleThemeMode(),
  },
  {
    id: 'daxquery.open',
    category: 'palette',
    combos: [],
    label: { 'pt-BR': 'Abrir DAX Query View', 'en-US': 'Open DAX Query View', 'es-ES': 'Abrir DAX Query View', 'fr-FR': "Ouvrir la vue Requête DAX" },
    action: () => useBiStore.getState().setActiveView('daxquery'),
  },
  {
    id: 'file.exportPbip',
    category: 'palette',
    combos: [],
    label: { 'pt-BR': 'Exportar .pbip', 'en-US': 'Export .pbip', 'es-ES': 'Exportar .pbip', 'fr-FR': "Exporter .pbip" },
    // Ribbon.tsx: handleExportPbip tem estado local (diálogo de pasta,
    // confirmação de sobrescrita) — a paleta só dispara via actionBus
    // para não duplicar essa lógica (handledElsewhere=false pois a
    // paleta precisa ativamente emitir o evento, ver commandPalette.ts).
    action: () => emitShortcutAction('export-pbip'),
  },
  // 'window.new' (Ctrl+Shift+N) fica fora até o motor Rust ter estado por
  // janela: hoje AppState.dax_model/db são globais e duas janelas
  // misturariam os projetos. Plano em docs/V013.md; openNewAppWindow() já
  // existe em tauriBridge.ts.
];

export const SHORTCUT_CATEGORY_LABEL: Record<string, Record<string, string>> = {
  file: { 'pt-BR': 'Arquivo', 'en-US': 'File', 'es-ES': 'Archivo', 'fr-FR': "Fichier" },
  edit: { 'pt-BR': 'Editar', 'en-US': 'Edit', 'es-ES': 'Editar', 'fr-FR': "Édition" },
  canvas: { 'pt-BR': 'Canvas do relatório', 'en-US': 'Report canvas', 'es-ES': 'Lienzo del informe', 'fr-FR': "Canevas du rapport" },
  navigation: { 'pt-BR': 'Navegação', 'en-US': 'Navigation', 'es-ES': 'Navegación', 'fr-FR': "Navigation" },
  view: { 'pt-BR': 'Visualização', 'en-US': 'View', 'es-ES': 'Visualización', 'fr-FR': "Affichage" },
  daxquery: { 'pt-BR': 'DAX Query View', 'en-US': 'DAX Query View', 'es-ES': 'DAX Query View', 'fr-FR': "Vue Requête DAX" },
  palette: { 'pt-BR': 'Paleta de comandos', 'en-US': 'Command palette', 'es-ES': 'Paleta de comandos', 'fr-FR': "Palette de commandes" },
  help: { 'pt-BR': 'Ajuda', 'en-US': 'Help', 'es-ES': 'Ayuda', 'fr-FR': "Aide" },
};

export function getShortcutById(id: string): ShortcutDef | undefined {
  return SHORTCUTS.find(s => s.id === id);
}

/** Rótulo formatado (ex.: "Ctrl+S") do primeiro combo de um atalho — usado nos tooltips da faixa. */
export function getShortcutHint(id: string, isMac = isMacPlatform()): string {
  const def = getShortcutById(id);
  if (!def || !def.combos.length) return '';
  return formatCombo(def.combos[0], isMac);
}

/**
 * Detecta conflitos: duas definições diferentes reivindicando a MESMA
 * combinação de teclas em escopos que se sobrepõem (global sempre se
 * sobrepõe a qualquer escopo; dois escopos só colidem se compartilharem
 * uma view). Usado pelo teste do registro — nunca deve haver conflitos.
 */
export function findShortcutConflicts(defs: ShortcutDef[] = SHORTCUTS): { comboKey: string; ids: string[] }[] {
  const byCombo = new Map<string, { id: string; scope?: string[] }[]>();
  for (const def of defs) {
    for (const combo of def.combos) {
      const key = comboKey(combo);
      const list = byCombo.get(key) || [];
      list.push({ id: def.id, scope: def.scope });
      byCombo.set(key, list);
    }
  }

  const conflicts: { comboKey: string; ids: string[] }[] = [];
  for (const [key, entries] of byCombo.entries()) {
    if (entries.length < 2) continue;
    const clashingIds: string[] = [];
    for (let i = 0; i < entries.length; i++) {
      for (let j = i + 1; j < entries.length; j++) {
        const a = entries[i];
        const b = entries[j];
        const aGlobal = !a.scope;
        const bGlobal = !b.scope;
        const overlap =
          aGlobal || bGlobal || (a.scope || []).some(s => (b.scope || []).includes(s));
        if (overlap) {
          if (!clashingIds.includes(a.id)) clashingIds.push(a.id);
          if (!clashingIds.includes(b.id)) clashingIds.push(b.id);
        }
      }
    }
    if (clashingIds.length > 1) {
      conflicts.push({ comboKey: key, ids: clashingIds });
    }
  }
  return conflicts;
}
