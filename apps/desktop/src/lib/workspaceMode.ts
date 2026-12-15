import type { ActiveView } from '../types/bi';
import type { SupportedLanguage } from '../i18n/types';

export type WorkspaceMode = 'essential' | 'analyst' | 'expert';
export type RibbonTab = 'inicio' | 'inserir' | 'modelagem' | 'exibir' | 'ajuda';
export const WORKSPACE_MODES: readonly WorkspaceMode[] = ['essential', 'analyst', 'expert'];
export function normalizeWorkspaceMode(value: unknown): WorkspaceMode {
  return WORKSPACE_MODES.includes(value as WorkspaceMode) ? value as WorkspaceMode : 'essential';
}

const VIEWS: Record<WorkspaceMode, readonly ActiveView[]> = {
  essential: ['report', 'data', 'dashboard'],
  analyst: ['report', 'data', 'dashboard', 'model', 'query', 'metabase'],
  expert: ['report', 'data', 'dashboard', 'model', 'query', 'metabase', 'daxquery', 'daxcompliance', 'governance'],
};
export function showNavigationView(mode: WorkspaceMode, view: ActiveView, active?: ActiveView): boolean {
  // A shortcut or a downgrade must not discard an active advanced editor.
  return view === active || VIEWS[mode].includes(view);
}
export function showRibbonTab(mode: WorkspaceMode, tab: RibbonTab): boolean {
  return mode !== 'essential' || tab !== 'modelagem';
}
export function effectiveRibbonTab(mode: WorkspaceMode, tab: RibbonTab): RibbonTab {
  return showRibbonTab(mode, tab) ? tab : 'inicio';
}

export const workspaceModeLabels: Record<SupportedLanguage, {title:string; essential:string; analyst:string; expert:string; hint:string}> = {
  'fr-FR': {title:'Mode de travail', essential:'Essentiel', analyst:'Analyste', expert:'Expert', hint:'Simplifie les menus sans modifier vos données, vos rapports ni vos droits. Toutes les fonctions restent accessibles en mode Expert.'},
  'en-US': {title:'Workspace mode', essential:'Essential', analyst:'Analyst', expert:'Expert', hint:'Simplifies menus without changing your data, reports or permissions. Expert mode exposes all features.'},
  'pt-BR': {title:'Modo de trabalho', essential:'Essencial', analyst:'Analista', expert:'Especialista', hint:'Simplifica os menus sem alterar dados, relatórios ou permissões. O modo Especialista exibe todos os recursos.'},
  'es-ES': {title:'Modo de trabajo', essential:'Esencial', analyst:'Analista', expert:'Experto', hint:'Simplifica los menús sin cambiar datos, informes ni permisos. El modo Experto muestra todas las funciones.'},
};
