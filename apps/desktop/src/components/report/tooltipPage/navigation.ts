import { Page } from '../../../types/bi';

/**
 * Páginas marcadas como ocultas ou de dica de ferramenta ficam fora da
 * navegação do Modo Apresentação — elas só existem para serem renderizadas
 * em miniatura dentro do popover de hover, nunca como um destino de
 * navegação normal.
 */
export function visiblePagesForPresentation(pages: Page[], isPresentationMode: boolean): Page[] {
  if (!isPresentationMode) return pages;
  return pages.filter(p => !p.isHidden && !p.tooltipPage?.enabled);
}

/** Preserve the report's explicit start page; legacy imports use the first normal page. */
export function resolveImportedActivePage(pages: Page[], activePageId?: string | null): string {
  return pages.find(p => p.id === activePageId)?.id
    || pages.find(p => !p.isHidden && !p.tooltipPage?.enabled)?.id
    || pages[0]?.id || 'page_1';
}
