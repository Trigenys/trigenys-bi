import { describe, expect, it } from 'vitest';
import { visiblePagesForPresentation, resolveImportedActivePage } from '../navigation';
import type { Page } from '../../../../types/bi';

const pages: Page[] = [
  { id: 'p_home', name: 'Início', order: 1, visuals: [] },
  { id: 'p_tooltip', name: 'Dica Região', order: 2, visuals: [], tooltipPage: { enabled: true, fields: ['Regiao'] } },
  { id: 'p_hidden', name: 'Detalhe', order: 3, visuals: [], isHidden: true },
  { id: 'p_tooltip_disabled', name: 'Dica Antiga', order: 3, visuals: [], tooltipPage: { enabled: false } },
];

describe('visiblePagesForPresentation', () => {
  it('fora do Modo Apresentação, mostra todas as páginas (inclusive dicas)', () => {
    expect(visiblePagesForPresentation(pages, false)).toHaveLength(4);
  });

  it('no Modo Apresentação, oculta páginas marcadas ocultas e dicas habilitadas', () => {
    const visible = visiblePagesForPresentation(pages, true);
    expect(visible.map(p => p.id)).toEqual(['p_home', 'p_tooltip_disabled']);
  });
});

describe('resolveImportedActivePage', () => {
  it('preserves the source active page without reordering the tabs', () => {
    expect(resolveImportedActivePage(pages, 'p_tooltip_disabled')).toBe('p_tooltip_disabled');
    expect(pages.map(p => p.id)).toEqual(['p_home', 'p_tooltip', 'p_hidden', 'p_tooltip_disabled']);
  });
  it('falls back to the first normal page, or the first page if all are hidden', () => {
    expect(resolveImportedActivePage([pages[1], pages[2], pages[0]], 'missing')).toBe('p_home');
    expect(resolveImportedActivePage([pages[1], pages[2]])).toBe('p_tooltip');
    expect(resolveImportedActivePage([])).toBe('page_1');
  });
});
